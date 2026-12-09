mod metrics;
mod state;
#[cfg(test)]
mod tests;
mod upstream;

use std::{
    env,
    error::Error,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        Path, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use reqwest::{Client, Url};
use tokio::{
    net::TcpListener,
    sync::{OwnedSemaphorePermit, Semaphore, broadcast, watch},
    time::timeout,
};
use uuid::Uuid;

use metrics::Source;
use state::App;

type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;
const MAX_JPEG: usize = 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
const NO_STORE: (header::HeaderName, &str) = (header::CACHE_CONTROL, "no-store");

#[derive(Clone)]
struct Web {
    app: App,
    client: Client,
    event_origin: Url,
    viewers: Arc<Semaphore>,
    downloads: Arc<Semaphore>,
    photo_upstream: Arc<Semaphore>,
    stopping: watch::Receiver<bool>,
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn setting(name: &str, default: &str) -> AppResult<String> {
    match env::var(name) {
        Ok(value) => Ok(value),
        Err(env::VarError::NotPresent) => Ok(default.into()),
        Err(_) => Err(format!("{name} must be UTF-8").into()),
    }
}

fn origin(name: &str, default: &str, scheme: &str) -> AppResult<Url> {
    Url::parse(&setting(name, default)?)
        .ok()
        .filter(|url| {
            url.scheme() == scheme
                && url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        })
        .ok_or_else(|| format!("{name} must be a {scheme} URL without credentials").into())
}

fn client() -> reqwest::Result<Client> {
    Client::builder()
        .connect_timeout(REQUEST_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .build()
}

async fn bounded_body(mut response: reqwest::Response, max: usize) -> Option<Bytes> {
    if response
        .content_length()
        .is_some_and(|size| size > max as u64)
    {
        return None;
    }
    let mut buffer = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > max - buffer.len() {
            return None;
        }
        buffer.extend_from_slice(&chunk);
    }
    Some(Bytes::from(buffer.into_boxed_slice()))
}

fn static_file(content: &'static str, mime: &'static str) -> Response {
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::CACHE_CONTROL, "no-cache"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
    ];
    (headers, content).into_response()
}

fn router(web: Web) -> Router {
    Router::new()
        .route("/favicon.ico", get(|| async { StatusCode::NO_CONTENT }))
        .route("/", get(|| async { static_file(include_str!("../static/index.html"), "text/html; charset=utf-8") }))
        .route("/dashboard.css", get(|| async { static_file(include_str!("../static/dashboard.css"), "text/css; charset=utf-8") }))
        .route("/dashboard.js", get(|| async { static_file(include_str!("../static/dashboard.js"), "text/javascript; charset=utf-8") }))
        .route("/health", get(|State(web): State<Web>| async move {
            ([NO_STORE], Json(serde_json::json!({"service":"where-wolf-dashboard","status":"healthy","metrics_source":web.app.metrics_source})))
        }))
        .route("/api/photos/{id}", get(photo))
        .route("/ws", get(viewer))
        .with_state(web)
}

struct Download {
    jpeg: Bytes,
    _permit: OwnedSemaphorePermit,
}

impl AsRef<[u8]> for Download {
    fn as_ref(&self) -> &[u8] {
        &self.jpeg
    }
}

async fn photo(State(web): State<Web>, Path(id): Path<Uuid>) -> Response {
    if !web.app.has_photo(id) {
        return (StatusCode::NOT_FOUND, [NO_STORE]).into_response();
    }
    let Ok(permit) = web.downloads.try_acquire_owned() else {
        return (StatusCode::SERVICE_UNAVAILABLE, [NO_STORE]).into_response();
    };
    let Ok(Ok(upstream)) =
        timeout(Duration::from_secs(3), web.photo_upstream.acquire_owned()).await
    else {
        return (StatusCode::SERVICE_UNAVAILABLE, [NO_STORE]).into_response();
    };
    let url = web
        .event_origin
        .join(&format!("/photos/{id}"))
        .expect("HTTP origin and UUID");
    let failure = || (StatusCode::BAD_GATEWAY, [NO_STORE]).into_response();
    let Ok(response) = web.client.get(url).send().await else {
        return failure();
    };
    if response.status() == StatusCode::NOT_FOUND {
        return (StatusCode::NOT_FOUND, [NO_STORE]).into_response();
    }
    if !response.status().is_success()
        || response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            != Some("image/jpeg")
    {
        return failure();
    }
    let Some(jpeg) = bounded_body(response, MAX_JPEG).await else {
        return failure();
    };
    drop(upstream);
    let bytes = Bytes::from_owner(Download {
        jpeg,
        _permit: permit,
    });
    (
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "private, max-age=86400, immutable"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response()
}

fn same_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Some(uri) = origin
        .to_str()
        .ok()
        .and_then(|value| value.parse::<Uri>().ok())
    else {
        return false;
    };
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    matches!(uri.scheme_str(), Some("http" | "https"))
        && uri
            .authority()
            .zip(host)
            .is_some_and(|(origin, host)| origin.as_str().eq_ignore_ascii_case(host))
}

async fn viewer(State(web): State<Web>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    if !same_origin(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(permit) = web.viewers.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    upgrade
        .read_buffer_size(4096)
        .write_buffer_size(0)
        .max_message_size(4096)
        .max_frame_size(4096)
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            serve_viewer(web, socket).await;
        })
}

async fn send(socket: &mut WebSocket, message: Message) -> bool {
    matches!(
        timeout(REQUEST_TIMEOUT, socket.send(message)).await,
        Ok(Ok(()))
    )
}

async fn serve_viewer(web: Web, mut socket: WebSocket) {
    let (snapshot, mut updates) = web.app.subscribe();
    let mut stopping = web.stopping;
    if !send(&mut socket, Message::Text(snapshot.into())).await {
        return;
    }
    loop {
        if *stopping.borrow() {
            break;
        }
        let message = tokio::select! {
            biased;
            _ = stopping.changed() => break,
            request = socket.recv() => match request {
                Some(Ok(Message::Ping(payload))) => Message::Pong(payload),
                Some(Ok(Message::Pong(_))) => continue,
                _ => break,
            },
            update = updates.recv() => match update {
                Ok(update) => Message::Text(update.as_ref().into()),
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let (snapshot, current) = web.app.subscribe();
                    updates = current;
                    Message::Text(snapshot.into())
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        };
        if !send(&mut socket, message).await {
            break;
        }
    }
    let _ = send(&mut socket, Message::Close(None)).await;
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! { result = tokio::signal::ctrl_c() => result, _ = term.recv() => Ok(()) }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> AppResult<()> {
    let address: SocketAddr = setting("DASHBOARD_LISTEN", "0.0.0.0:8080")?
        .parse()
        .map_err(|_| "invalid DASHBOARD_LISTEN")?;
    let client = client()?;
    if env::args().nth(1).as_deref() == Some("healthcheck") {
        client
            .get(format!("http://127.0.0.1:{}/health", address.port()))
            .send()
            .await?
            .error_for_status()?;
        return Ok(());
    }
    let source = match setting("DASHBOARD_METRICS_MODE", "mock")?.as_str() {
        "mock" => Source::Mock,
        "host" => Source::Host {
            stat: setting("DASHBOARD_CPU_STAT", "/host/stat")?.into(),
            meminfo: setting("DASHBOARD_MEMINFO", "/host/meminfo")?.into(),
            thermal: setting(
                "DASHBOARD_THERMAL_PATH",
                "/sys/class/thermal/thermal_zone0/temp",
            )?
            .into(),
        },
        _ => return Err("DASHBOARD_METRICS_MODE must be mock or host".into()),
    };
    let alert_class = setting("ALERT_CLASS", "Wolf")?;
    if !["Wolf", "Dog", "Fox"].contains(&alert_class.as_str()) {
        return Err("invalid ALERT_CLASS".into());
    }
    let events = origin(
        "DASHBOARD_EVENT_WS",
        "ws://event-manager:8003/ws/events",
        "ws",
    )?;
    let event_origin = origin(
        "DASHBOARD_EVENT_ORIGIN",
        "http://event-manager:8003",
        "http",
    )?;
    let camera_health =
        origin("DASHBOARD_CAMERA_ORIGIN", "http://camera:8002", "http")?.join("/health")?;
    let inference_health = origin(
        "DASHBOARD_INFERENCE_ORIGIN",
        "http://inference:8001",
        "http",
    )?
    .join("/health")?;
    let app = App::new(source.label(), alert_class);
    let listener = TcpListener::bind(address).await?;
    let (stop, stopping) = watch::channel(false);
    let web = Web {
        app: app.clone(),
        client: client.clone(),
        event_origin,
        viewers: Arc::new(Semaphore::new(8)),
        downloads: Arc::new(Semaphore::new(8)),
        photo_upstream: Arc::new(Semaphore::new(4)),
        stopping,
    };
    let tasks = [
        tokio::spawn(metrics::collect(app.clone(), source)),
        tokio::spawn(upstream::events(app.clone(), events)),
        tokio::spawn(upstream::check_health(
            app,
            client,
            camera_health,
            inference_health,
        )),
    ];
    let outcome = axum::serve(listener, router(web))
        .with_graceful_shutdown(async move {
            let _ = shutdown_signal().await;
            stop.send_replace(true);
        })
        .await;
    for task in tasks {
        task.abort();
    }
    outcome.map_err(Into::into)
}
