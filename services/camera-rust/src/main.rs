mod capture;
#[cfg(test)]
mod http_tests;
mod inference;
mod publisher;
mod state;

use std::{
    env::{self, VarError},
    error::Error,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use capture::Camera;
use reqwest::{Client, Url};
use state::CameraState;
use tokio::{
    net::TcpListener,
    sync::watch,
    time::{Instant, sleep_until},
};

const WIDTH: u16 = 800;
const HEIGHT: u16 = 600;
const FPS: u64 = 2;
const PERIOD_MS: u64 = 1000 / FPS;

type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

fn setting(name: &str, default: &str) -> AppResult<String> {
    match env::var(name) {
        Ok(value) => Ok(value),
        Err(VarError::NotPresent) => Ok(default.to_owned()),
        Err(error) => Err(format!("{name}: {error}").into()),
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn client(timeout: Duration) -> reqwest::Result<Client> {
    Client::builder()
        .connect_timeout(timeout.min(Duration::from_secs(2)))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .build()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> AppResult<()> {
    let port: u16 = setting("CAMERA_PORT", "8002")?
        .parse()
        .map_err(|_| "invalid CAMERA_PORT")?;
    if env::args().nth(1).as_deref() == Some("healthcheck") {
        client(Duration::from_secs(2))?
            .get(format!("http://127.0.0.1:{port}/health"))
            .send()
            .await?
            .error_for_status()?;
        return Ok(());
    }
    let host: IpAddr = setting("CAMERA_HOST", "0.0.0.0")?
        .parse()
        .map_err(|_| "invalid CAMERA_HOST")?;
    let inference_url = Url::parse(&setting("INFERENCE_URL", "http://inference:8001/predict")?)
        .map_err(|_| "invalid INFERENCE_URL")?;
    if inference_url.scheme() != "http"
        || inference_url.host().is_none()
        || !inference_url.username().is_empty()
        || inference_url.password().is_some()
    {
        return Err("INFERENCE_URL must be an HTTP URL without credentials".into());
    }
    let seconds: u64 = setting("INFERENCE_TIMEOUT_SECONDS", "3")?
        .parse()
        .map_err(|_| "invalid INFERENCE_TIMEOUT_SECONDS")?;
    if !(1..=120).contains(&seconds) {
        return Err("INFERENCE_TIMEOUT_SECONDS must be between 1 and 120".into());
    }
    let camera_id = setting("CAMERA_ID", "camera-1")?;
    if camera_id.is_empty() || camera_id.len() > 64 || camera_id.chars().any(char::is_control) {
        return Err("CAMERA_ID must contain 1 to 64 bytes and no control characters".into());
    }
    let inference_client = client(Duration::from_secs(seconds))?;
    let listener = TcpListener::bind(SocketAddr::new(host, port)).await?;
    let (mode, camera, helper) = match setting("CAMERA_MODE", "pi")?.as_str() {
        "mock" => {
            let path = env::var_os("CAMERA_MOCK_JPEG").map(PathBuf::from);
            ("mock", Camera::mock(path.as_deref()).await?, None)
        }
        "pi" => {
            let program = setting("CAMERA_RPICAM_VID", "rpicam-vid")?;
            let (sender, receiver) = watch::channel(None);
            let helper = tokio::spawn(capture::supervise(sender, program));
            ("pi", Camera::Pi(receiver), Some(helper))
        }
        _ => return Err("CAMERA_MODE must be pi or mock".into()),
    };
    let state = CameraState::new(mode, camera_id, Duration::from_secs(seconds + 2));
    let event_url = setting("CAMERA_EVENT_WS_URL", "")?;
    let (publisher, mut publisher_task) = if event_url.is_empty() {
        (None, None)
    } else {
        let url = Url::parse(&event_url).map_err(|_| "invalid CAMERA_EVENT_WS_URL")?;
        if url.scheme() != "ws"
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(
                "CAMERA_EVENT_WS_URL must be an internal ws URL without credentials".into(),
            );
        }
        let max_age = setting("CAMERA_EVENT_MAX_AGE_SECONDS", "10")?
            .parse::<u64>()
            .ok()
            .filter(|seconds| (1..=120).contains(seconds))
            .ok_or("invalid CAMERA_EVENT_MAX_AGE_SECONDS")?;
        let (publisher, task) = publisher::start(
            url,
            max_age * 1000,
            state.lock().unwrap().publisher_metrics(),
        );
        (Some(publisher), Some(task))
    };
    let (stop, mut worker_stop) = watch::channel(false);
    let mut server_stop = stop.subscribe();
    let worker_state = state.clone();
    let mut worker = tokio::spawn(async move {
        tokio::select! {
            biased;
            _ = worker_stop.changed() => {},
            _ = run(camera, inference_client, inference_url, worker_state, publisher) => {},
        }
    });
    let server = axum::serve(listener, state::router(state)).with_graceful_shutdown(async move {
        let _ = server_stop.changed().await;
    });
    let mut server = Box::pin(async { server.await });
    let mut shutdown = Box::pin(shutdown_signal());
    let outcome: AppResult<()> = tokio::select! {
        result = &mut shutdown => result.map_err(Into::into),
        result = &mut server => Err(format!("camera HTTP server exited: {result:?}").into()),
        result = &mut worker => Err(format!("camera pipeline exited: {result:?}").into()),
    };
    stop.send_replace(true);
    if !worker.is_finished() {
        worker.await?;
    }
    if let Some(task) = publisher_task.take() {
        task.abort();
        let _ = task.await;
    }
    if let Some(helper) = helper {
        helper.await?;
    }
    if outcome.is_ok() {
        let _ = tokio::time::timeout(Duration::from_secs(2), &mut server).await;
    }
    outcome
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

fn slot_at(next_slot: u64, elapsed: Duration) -> u64 {
    next_slot.max((elapsed.as_millis() / u128::from(PERIOD_MS)) as u64)
}

async fn run(
    mut camera: Camera,
    client: Client,
    url: Url,
    state: Arc<Mutex<CameraState>>,
    publisher: Option<publisher::Publisher>,
) {
    let start = Instant::now();
    let mut next_slot = 0;
    loop {
        sleep_until(start + Duration::from_millis(next_slot * PERIOD_MS)).await;
        let slot = slot_at(next_slot, start.elapsed());
        let attempted_at = unix_ms();
        state.lock().unwrap().start_slot(slot, slot - next_slot);
        next_slot = slot + 1;
        let message = match camera.next().await {
            Ok(capture) => {
                state.lock().unwrap().start_prediction();
                let result = inference::predict(&client, &url, capture.jpeg.clone()).await;
                state
                    .lock()
                    .unwrap()
                    .finish_prediction(slot, capture, result)
            }
            Err(_) => {
                let mut state = state.lock().unwrap();
                state.capture_failed();
                state.failed_event(slot, attempted_at, state::Failure::Capture)
            }
        };
        if let Some(publisher) = &publisher {
            publisher.offer(message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrun_selects_current_slot_without_replaying() {
        assert_eq!(slot_at(0, Duration::ZERO), 0);
        assert_eq!(slot_at(1, Duration::from_millis(499)), 1);
        assert_eq!(slot_at(1, Duration::from_millis(1499)), 2);
        assert_eq!(slot_at(3, Duration::from_millis(1500)), 3);
    }
}
