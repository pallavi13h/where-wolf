mod config;
mod detection;
mod gallery;
#[cfg(test)]
mod tests;
mod workers;

use std::{
    env,
    error::Error,
    net::SocketAddr,
    ops::Deref,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{
        Path, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use reqwest::Client;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, broadcast, mpsc, watch},
    task::JoinHandle,
    time::{Instant, interval, timeout},
};
use uuid::Uuid;

use crate::{
    config::{Config, Mode, value},
    detection::{Delivery, Detector, Photo, Record, VERSION, Wire},
    gallery::Gallery,
    workers::{ALERT_QUEUE, Job, PHOTO_QUEUE, TelegramJob, Worker},
};

type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;
const IO_TIMEOUT: Duration = Duration::from_secs(3);

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Serialize)]
struct WorkerStatus {
    mode: Mode,
    queued: u64,
    queue_dropped: u64,
    completed: u64,
    attempts: u64,
    failures: u64,
    last_outcome: Option<Delivery>,
}

impl WorkerStatus {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            queued: 0,
            queue_dropped: 0,
            completed: 0,
            attempts: 0,
            failures: 0,
            last_outcome: None,
        }
    }

    fn enqueue(&mut self, queued: bool) {
        if queued {
            self.queued += 1;
        } else {
            self.queue_dropped += 1;
            self.last_outcome = Some(Delivery::QueueFull);
        }
    }
}

struct Shared {
    detector: Mutex<Detector>,
    gallery: Gallery,
    updates: broadcast::Sender<Value>,
    photo_jobs: mpsc::Sender<Job>,
    telegram_jobs: mpsc::Sender<TelegramJob>,
    speaker_jobs: mpsc::Sender<Job>,
    telegram: Mutex<WorkerStatus>,
    speaker: Mutex<WorkerStatus>,
    photo_errors: AtomicU64,
    storage_errors: AtomicU64,
    camera_connections: AtomicU64,
    camera_connected: AtomicU64,
    ingestion_connections: Arc<Semaphore>,
    dashboard_connections: Arc<Semaphore>,
    photo_requests: Arc<Semaphore>,
    alert_age: Duration,
    stopping: watch::Receiver<bool>,
}

#[derive(Clone)]
struct App(Arc<Shared>);

impl Deref for App {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        &self.0
    }
}

impl App {
    fn publish(&self, record: &Record) {
        if self.updates.receiver_count() > 0 {
            let _ = self.updates.send(
                json!({"version": VERSION, "type": "event", "event": *record.lock().unwrap()}),
            );
        }
    }

    async fn publish_gallery(&self) {
        if self.updates.receiver_count() > 0 {
            let _ = self.updates.send(json!({"version": VERSION, "type": "gallery", "photos": self.gallery.entries().await}));
        }
    }

    fn status(&self, worker: Worker) -> &Mutex<WorkerStatus> {
        match worker {
            Worker::Telegram => &self.telegram,
            Worker::Speaker => &self.speaker,
        }
    }

    fn storage_error(&self) {
        self.storage_errors.fetch_add(1, Relaxed);
    }
    fn photo_error(&self) {
        self.photo_errors.fetch_add(1, Relaxed);
    }
    fn attempt(&self, worker: Worker) {
        self.status(worker).lock().unwrap().attempts += 1;
    }

    async fn finish(&self, worker: Worker, record: &Record, outcome: Delivery) {
        let id = {
            let mut event = record.lock().unwrap();
            match worker {
                Worker::Telegram => event.telegram = outcome,
                Worker::Speaker => event.speaker = outcome,
            }
            event.id
        };
        {
            let mut status = self.status(worker).lock().unwrap();
            status.completed += 1;
            status.last_outcome = Some(outcome);
            if matches!(outcome, Delivery::Failed | Delivery::TimedOut) {
                status.failures += 1;
            }
        }
        self.publish(record);
        if self.gallery.update(id).await.is_err() {
            self.storage_error();
        }
    }

    fn queue_telegram(&self, job: Job, photo: Option<axum::body::Bytes>) {
        if job.event.lock().unwrap().telegram == Delivery::Disabled {
            return;
        }
        let event = job.event.clone();
        let queued = self
            .telegram_jobs
            .try_send(TelegramJob { job, photo })
            .is_ok();
        self.telegram.lock().unwrap().enqueue(queued);
        if !queued {
            event.lock().unwrap().telegram = Delivery::QueueFull;
            self.publish(&event);
        }
    }

    fn ingest(&self, frame: Wire) {
        let wall = unix_ms();
        let now = Instant::now();
        let event = self.detector.lock().unwrap().ingest(frame, wall, now);
        let Some(event) = event else {
            return;
        };
        let deadline = now
            + self.alert_age.saturating_sub(Duration::from_millis(
                wall.saturating_sub(event.lock().unwrap().frame.captured_at_unix_ms),
            ));
        if event.lock().unwrap().speaker != Delivery::Disabled {
            let queued = self
                .speaker_jobs
                .try_send(Job {
                    event: event.clone(),
                    deadline,
                })
                .is_ok();
            self.speaker.lock().unwrap().enqueue(queued);
            if !queued {
                event.lock().unwrap().speaker = Delivery::QueueFull;
            }
        }
        if self
            .photo_jobs
            .try_send(Job {
                event: event.clone(),
                deadline,
            })
            .is_err()
        {
            self.detector.lock().unwrap().counters.photo_queue_dropped += 1;
            event.lock().unwrap().photo = Photo::QueueFull;
            self.queue_telegram(
                Job {
                    event: event.clone(),
                    deadline,
                },
                None,
            );
        }
        self.publish(&event);
    }

    fn health(&self) -> Value {
        json!({
            "version": VERSION, "service": "where-wolf-event-manager", "status": "healthy",
            "camera_connections": self.camera_connections.load(Relaxed),
            "camera_connected": self.camera_connected.load(Relaxed),
            "photo_errors": self.photo_errors.load(Relaxed), "storage_errors": self.storage_errors.load(Relaxed),
            "counters": self.detector.lock().unwrap().counters,
        })
    }

    fn notifications(&self) -> Value {
        json!({"telegram": *self.telegram.lock().unwrap(), "speaker": *self.speaker.lock().unwrap()})
    }

    fn stats(&self) -> detection::Stats {
        self.detector.lock().unwrap().stats(Instant::now())
    }
    fn recent(&self) -> Vec<detection::Event> {
        self.detector.lock().unwrap().recent()
    }

    async fn snapshot(&self) -> Value {
        let photos = self.gallery.entries().await;
        json!({"version": VERSION, "type": "snapshot", "health": self.health(), "stats": self.stats(),
            "events": self.recent(), "photos": photos, "notifications": self.notifications()})
    }
}

fn router(app: App) -> Router {
    Router::new()
        .route(
            "/health",
            get(|State(app): State<App>| async move { Json(app.health()) }),
        )
        .route(
            "/stats",
            get(|State(app): State<App>| async move { Json(app.stats()) }),
        )
        .route(
            "/events",
            get(|State(app): State<App>| async move { Json(app.recent()) }),
        )
        .route(
            "/photos",
            get(|State(app): State<App>| async move { Json(app.gallery.entries().await) }),
        )
        .route("/photos/{id}", get(photo))
        .route(
            "/notifications",
            get(|State(app): State<App>| async move { Json(app.notifications()) }),
        )
        .route("/ws/camera", get(ingestion))
        .route("/ws/events", get(feed))
        .with_state(app)
}

async fn photo(State(app): State<App>, Path(id): Path<Uuid>) -> Response {
    let Ok(permit) = app.photo_requests.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match app.gallery.photo(id).await {
        Some(jpeg) => {
            struct Download {
                jpeg: axum::body::Bytes,
                _permit: tokio::sync::OwnedSemaphorePermit,
            }
            impl AsRef<[u8]> for Download {
                fn as_ref(&self) -> &[u8] {
                    &self.jpeg
                }
            }
            let body = axum::body::Bytes::from_owner(Download {
                jpeg,
                _permit: permit,
            });
            (
                [
                    (header::CONTENT_TYPE, "image/jpeg"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                body,
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn ingestion(State(app): State<App>, ws: WebSocketUpgrade) -> Response {
    let Ok(permit) = app.ingestion_connections.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.read_buffer_size(4096)
        .write_buffer_size(0)
        .max_message_size(detection::MAX_MESSAGE)
        .max_frame_size(detection::MAX_MESSAGE)
        .on_upgrade(move |mut socket| async move {
            let _permit = permit;
            let mut stopping = app.stopping.clone();
            app.camera_connections.fetch_add(1, Relaxed);
            app.camera_connected.fetch_add(1, Relaxed);
            loop {
                if *stopping.borrow() {
                    break;
                }
                let message = tokio::select! {
                    biased;
                    _ = stopping.changed() => break,
                    message = timeout(Duration::from_secs(35), socket.recv()) => message,
                };
                match message {
                    Ok(Some(Ok(Message::Text(text)))) => {
                        match serde_json::from_str::<Wire>(&text) {
                            Ok(wire) => app.ingest(wire),
                            Err(_) => app.detector.lock().unwrap().counters.invalid += 1,
                        }
                    }
                    Ok(Some(Ok(Message::Ping(payload)))) => {
                        if !matches!(
                            timeout(IO_TIMEOUT, socket.send(Message::Pong(payload))).await,
                            Ok(Ok(()))
                        ) {
                            break;
                        }
                    }
                    Ok(Some(Ok(Message::Pong(_)))) => {}
                    Ok(Some(Ok(Message::Binary(_)))) => {
                        app.detector.lock().unwrap().counters.invalid += 1
                    }
                    _ => break,
                }
            }
            app.camera_connected.fetch_sub(1, Relaxed);
            let _ = timeout(IO_TIMEOUT, socket.send(Message::Close(None))).await;
        })
}

async fn send(socket: &mut WebSocket, value: Value) -> bool {
    matches!(
        timeout(
            IO_TIMEOUT,
            socket.send(Message::Text(value.to_string().into()))
        )
        .await,
        Ok(Ok(()))
    )
}

async fn feed(State(app): State<App>, ws: WebSocketUpgrade) -> Response {
    let Ok(permit) = app.dashboard_connections.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.read_buffer_size(4096).write_buffer_size(0).max_message_size(4096).max_frame_size(4096)
        .on_upgrade(move |mut socket| async move {
            let _permit = permit;
            let mut events = app.updates.subscribe();
            let mut stopping = app.stopping.clone();
            let mut tick = interval(Duration::from_secs(1));
            if !send(&mut socket, app.snapshot().await).await { return; }
            loop {
                if *stopping.borrow() { break; }
                let packet = tokio::select! {
                    biased;
                    _ = stopping.changed() => break,
                    message = socket.recv() => match message {
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        _ => continue,
                    },
                    _ = tick.tick() => json!({"version": VERSION, "type": "stats", "stats": app.stats(),
                        "health": app.health(), "notifications": app.notifications()}),
                    event = events.recv() => match event {
                        Ok(event) => event,
                        Err(broadcast::error::RecvError::Lagged(_)) => { events = app.updates.subscribe(); app.snapshot().await }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                };
                if !send(&mut socket, packet).await { return; }
            }
            let _ = timeout(IO_TIMEOUT, socket.send(Message::Close(None))).await;
        })
}

fn client(timeout: Duration) -> reqwest::Result<Client> {
    Client::builder()
        .connect_timeout(timeout.min(IO_TIMEOUT))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .build()
}

async fn application(
    config: Config,
    stopping: watch::Receiver<bool>,
) -> AppResult<(App, [JoinHandle<()>; 3])> {
    let (gallery, history) = Gallery::open(config.gallery).await?;
    let (photo_jobs, photos) = mpsc::channel(PHOTO_QUEUE);
    let (speaker_jobs, speaker) = mpsc::channel(ALERT_QUEUE);
    let (telegram_jobs, telegram) = mpsc::channel(ALERT_QUEUE);
    let (updates, _) = broadcast::channel(32);
    let app = App(Arc::new(Shared {
        detector: Mutex::new(Detector::new(config.rules, history)),
        gallery,
        updates,
        photo_jobs,
        telegram_jobs,
        speaker_jobs,
        telegram: Mutex::new(WorkerStatus::new(config.telegram.mode)),
        speaker: Mutex::new(WorkerStatus::new(config.speaker.mode)),
        photo_errors: AtomicU64::default(),
        storage_errors: AtomicU64::default(),
        camera_connections: AtomicU64::default(),
        camera_connected: AtomicU64::default(),
        ingestion_connections: Arc::new(Semaphore::new(8)),
        dashboard_connections: Arc::new(Semaphore::new(8)),
        photo_requests: Arc::new(Semaphore::new(4)),
        alert_age: config.alert_age,
        stopping,
    }));
    let photos_client = client(IO_TIMEOUT)?;
    let telegram_client = client(config.telegram.timeout)?;
    let workers = [
        tokio::spawn(workers::photos(
            app.clone(),
            photos_client,
            config.photo_origin,
            photos,
        )),
        tokio::spawn(workers::telegram(
            app.clone(),
            telegram_client,
            config.telegram,
            telegram,
        )),
        tokio::spawn(workers::speaker(app.clone(), config.speaker, speaker)),
    ];
    Ok((app, workers))
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = term.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> AppResult<()> {
    let address: SocketAddr = value("EVENT_BIND", "0.0.0.0:8003")?
        .parse()
        .map_err(|_| "invalid EVENT_BIND")?;
    if env::args().nth(1).as_deref() == Some("healthcheck") {
        client(Duration::from_secs(2))?
            .get(format!("http://127.0.0.1:{}/health", address.port()))
            .send()
            .await?
            .error_for_status()?;
        return Ok(());
    }
    let listener = TcpListener::bind(address).await?;
    let (stop, mut server_stop) = watch::channel(false);
    let (app, workers) = application(Config::from_env()?, stop.subscribe()).await?;
    let server = axum::serve(listener, router(app)).with_graceful_shutdown(async move {
        let _ = server_stop.changed().await;
    });
    let mut server = Box::pin(async { server.await });
    let outcome = tokio::select! {
        signal = shutdown_signal() => signal,
        result = &mut server => {
            stop.send_replace(true);
            return result.map_err(Into::into);
        }
    };
    stop.send_replace(true);
    let _ = timeout(IO_TIMEOUT, &mut server).await;
    for task in workers {
        task.abort();
        let _ = task.await;
    }
    outcome.map_err(Into::into)
}
