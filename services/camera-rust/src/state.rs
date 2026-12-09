use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use tokio::time::Instant;

use crate::{
    HEIGHT, WIDTH,
    capture::Capture,
    inference::{PredictError, Prediction},
    publisher::{Event, PublisherMetrics},
};

const RETENTION: Duration = Duration::from_secs(90);
const MAX_FRAMES: usize = 32;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const NO_CACHE: [(header::HeaderName, &str); 1] = [(header::CACHE_CONTROL, "no-store")];

type Shared = Arc<Mutex<CameraState>>;

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Capture,
    Inference,
}

#[derive(Default, Serialize)]
struct Requests {
    total: u64,
    successful: u64,
    failed: u64,
}

#[derive(Default, Serialize)]
struct Counters {
    successful_frames: u64,
    failed_frames: u64,
    skipped_slots: u64,
    capture_errors: u64,
    prediction_requests: Requests,
}

// Carry this metadata across a future bounded event channel. The JPEG stays
// in the local buffer and can be retrieved through frame_path.
#[derive(Serialize)]
pub struct FrameResult {
    camera_id: String,
    session_id: String,
    slot: u64,
    pub captured_at_unix_ms: u64,
    frame_path: String,
    prediction: Prediction,
}

#[derive(Default)]
struct FrameBuffer {
    frames: VecDeque<(u64, Capture)>,
    bytes: usize,
}

impl FrameBuffer {
    fn remove_oldest(&mut self) {
        if let Some((_, capture)) = self.frames.pop_front() {
            self.bytes -= capture.jpeg.len();
        }
    }

    fn expire(&mut self) {
        while self
            .frames
            .front()
            .is_some_and(|(_, frame)| frame.received.elapsed() >= RETENTION)
        {
            self.remove_oldest();
        }
    }

    fn store(&mut self, slot: u64, capture: Capture) {
        self.expire();
        while self.frames.len() >= MAX_FRAMES || self.bytes + capture.jpeg.len() > MAX_BYTES {
            self.remove_oldest();
        }
        self.bytes += capture.jpeg.len();
        self.frames.push_back((slot, capture));
    }
}

pub struct CameraState {
    mode: &'static str,
    camera_id: String,
    session_id: String,
    stale_after: Duration,
    counters: Counters,
    last_slot: Option<u64>,
    last_success: Option<Instant>,
    failure: Option<Failure>,
    prediction_error: Option<PredictError>,
    results: Option<Arc<FrameResult>>,
    buffer: FrameBuffer,
    publisher: Arc<PublisherMetrics>,
}

impl CameraState {
    pub fn new(mode: &'static str, camera_id: String, stale_after: Duration) -> Shared {
        Arc::new(Mutex::new(Self {
            mode,
            camera_id,
            session_id: uuid::Uuid::new_v4().to_string(),
            stale_after,
            counters: Counters::default(),
            last_slot: None,
            last_success: None,
            failure: None,
            prediction_error: None,
            results: None,
            buffer: FrameBuffer::default(),
            publisher: Arc::default(),
        }))
    }

    pub fn start_slot(&mut self, slot: u64, skipped: u64) {
        self.last_slot = Some(slot);
        self.counters.skipped_slots += skipped;
        self.buffer.expire();
    }

    pub fn start_prediction(&mut self) {
        self.counters.prediction_requests.total += 1;
    }

    pub fn capture_failed(&mut self) {
        self.counters.capture_errors += 1;
        self.counters.failed_frames += 1;
        self.prediction_error = None;
        self.report_failure(Some(Failure::Capture));
    }

    pub fn publisher_metrics(&self) -> Arc<PublisherMetrics> {
        self.publisher.clone()
    }

    pub fn failed_event(&self, slot: u64, captured_at_unix_ms: u64, failure: Failure) -> Event {
        Event::Failed {
            camera_id: self.camera_id.clone(),
            session_id: self.session_id.clone(),
            slot,
            captured_at_unix_ms,
            failure,
        }
    }

    pub fn finish_prediction(
        &mut self,
        slot: u64,
        capture: Capture,
        result: Result<Prediction, PredictError>,
    ) -> Event {
        match result {
            Ok(prediction) => {
                self.counters.prediction_requests.successful += 1;
                self.counters.successful_frames += 1;
                self.last_success = Some(Instant::now());
                self.prediction_error = None;
                let frame = Arc::new(FrameResult {
                    camera_id: self.camera_id.clone(),
                    session_id: self.session_id.clone(),
                    slot,
                    captured_at_unix_ms: capture.captured_at_unix_ms,
                    frame_path: format!("/frames/{}/{slot}", self.session_id),
                    prediction,
                });
                self.results = Some(frame.clone());
                self.buffer.store(slot, capture);
                self.report_failure(None);
                Event::Success(frame)
            }
            Err(error) => {
                self.counters.prediction_requests.failed += 1;
                self.counters.failed_frames += 1;
                self.prediction_error = Some(error);
                self.report_failure(Some(Failure::Inference));
                self.failed_event(slot, capture.captured_at_unix_ms, Failure::Inference)
            }
        }
    }

    fn report_failure(&mut self, failure: Option<Failure>) {
        if self.failure != failure {
            match failure {
                Some(Failure::Inference) => {
                    eprintln!("Camera inference failed: {:?}", self.prediction_error)
                }
                Some(Failure::Capture) => eprintln!("Camera capture unavailable"),
                None => eprintln!("Camera pipeline recovered"),
            }
            self.failure = failure;
        }
    }

    fn status(&self) -> &'static str {
        if self.failure.is_some() {
            "unavailable"
        } else {
            match self.last_success {
                None => "starting",
                Some(last) if last.elapsed() < self.stale_after => "healthy",
                Some(_) => "stale",
            }
        }
    }
}

pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/", get(live))
        .route("/live", get(live))
        .route("/health", get(health))
        .route("/metrics", get(metrics))
        .route("/latest", get(latest))
        .route("/frames/{session}/{slot}", get(frame))
        .with_state(state)
}

async fn live() -> impl IntoResponse {
    (
        NO_CACHE,
        Json(serde_json::json!({"service": "where-wolf-camera", "status": "running"})),
    )
}

fn snapshot(state: &mut CameraState) -> serde_json::Value {
    state.buffer.expire();
    serde_json::json!({
        "service": "where-wolf-camera",
        "status": state.status(),
        "mode": state.mode,
        "camera_id": state.camera_id,
        "session_id": state.session_id,
        "width": WIDTH,
        "height": HEIGHT,
        "target_fps": crate::FPS,
        "successful_frames": state.counters.successful_frames,
        "failed_frames": state.counters.failed_frames,
        "skipped_slots": state.counters.skipped_slots,
        "capture_errors": state.counters.capture_errors,
        "prediction_requests": state.counters.prediction_requests,
        "last_slot": state.last_slot,
        "last_capture_unix_ms": state.results.as_ref().map(|r| r.captured_at_unix_ms),
        "failure": state.failure,
        "prediction_error": state.prediction_error,
        "buffer_frames": state.buffer.frames.len(),
        "buffer_bytes": state.buffer.bytes,
        "event_publisher": state.publisher.snapshot(),
    })
}

async fn health(State(state): State<Shared>) -> impl IntoResponse {
    let mut state = state.lock().unwrap();
    let code = if state.status() == "healthy" {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, NO_CACHE, Json(snapshot(&mut state)))
}

async fn metrics(State(state): State<Shared>) -> impl IntoResponse {
    (NO_CACHE, Json(snapshot(&mut state.lock().unwrap())))
}

async fn latest(State(state): State<Shared>) -> Response {
    let result = {
        let mut state = state.lock().unwrap();
        state.buffer.expire();
        state
            .results
            .as_ref()
            .filter(|result| {
                state
                    .buffer
                    .frames
                    .back()
                    .is_some_and(|(slot, _)| *slot == result.slot)
            })
            .cloned()
    };
    match result {
        Some(result) => (NO_CACHE, Json(result.as_ref())).into_response(),
        None => (StatusCode::NOT_FOUND, NO_CACHE).into_response(),
    }
}

async fn frame(
    State(state): State<Shared>,
    Path((session, slot)): Path<(String, u64)>,
) -> Response {
    let jpeg = {
        let mut state = state.lock().unwrap();
        state.buffer.expire();
        if state.session_id != session {
            return (StatusCode::NOT_FOUND, NO_CACHE).into_response();
        }
        state
            .buffer
            .frames
            .iter()
            .find(|(id, _)| *id == slot)
            .map(|(_, frame)| frame.jpeg.clone())
    };
    match jpeg {
        Some(jpeg) => (
            [(header::CONTENT_TYPE, "image/jpeg"), NO_CACHE[0].clone()],
            jpeg,
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, NO_CACHE).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Bytes;

    #[test]
    fn readiness_uses_monotonic_staleness_and_current_failure() {
        let state = CameraState::new("mock", "test-camera".into(), Duration::from_secs(1));
        let mut state = state.lock().unwrap();
        assert_eq!(state.status(), "starting");
        state.last_success = Some(Instant::now());
        assert_eq!(state.status(), "healthy");
        state.last_success = Some(Instant::now() - Duration::from_secs(2));
        assert_eq!(state.status(), "stale");
        state.capture_failed();
        assert_eq!(state.status(), "unavailable");
    }

    #[test]
    fn buffer_enforces_count_bytes_and_age() {
        let mut buffer = FrameBuffer::default();
        let mut capture = Capture {
            jpeg: Bytes::from(vec![0; 1024 * 1024]),
            received: Instant::now(),
            captured_at_unix_ms: 0,
        };
        for slot in 0..12 {
            buffer.store(slot, capture.clone());
        }
        assert_eq!(buffer.bytes, MAX_BYTES);
        assert_eq!(buffer.frames.front().unwrap().0, 4);
        buffer = FrameBuffer::default();
        capture.jpeg = Bytes::from_static(b"jpeg");
        capture.received -= RETENTION + Duration::from_secs(1);
        buffer.frames.push_back((0, capture.clone()));
        buffer.bytes = capture.jpeg.len();
        capture.received = Instant::now();
        for slot in 1..=34 {
            buffer.store(slot, capture.clone());
        }
        assert_eq!(buffer.frames.len(), MAX_FRAMES);
        assert_eq!(buffer.frames.front().unwrap().0, 3);
        assert_eq!(buffer.bytes, MAX_FRAMES * capture.jpeg.len());
        for (_, frame) in &mut buffer.frames {
            frame.received -= RETENTION;
        }
        buffer.expire();
        assert!(buffer.frames.is_empty());
        assert_eq!(buffer.bytes, 0);
    }
}
