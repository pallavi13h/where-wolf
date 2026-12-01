use std::sync::Arc;
use std::time::Instant;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Request, State, multipart::MultipartRejection},
    http::{HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};

use serde_json::{Value, json};

use tokio::sync::{mpsc, oneshot};

use crate::config::*;
use crate::inference::InferenceError;
use crate::metrics::Metrics;
use crate::worker::InferenceJob;

// ========================================
// Shared application state
// ========================================

#[derive(Clone)]
pub struct AppState {
    pub worker: mpsc::Sender<InferenceJob>,

    pub metrics: Arc<Metrics>,
}

// ========================================
// Standard JSON error response
// ========================================

fn error_response(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "detail": message
        })),
    )
        .into_response()
}

// ========================================
// GET /
// ========================================

async fn root(State(state): State<AppState>) -> Json<Value> {
    Json(json!({

        "service": SERVICE_NAME,

        "version": SERVICE_VERSION,

        "model": MODEL_NAME,

        "backend": MODEL_BACKEND,

        "status": if state.worker.is_closed() {
            "not_ready"
        } else {
            "running"
        },
    }))
}

// ========================================
// GET /health
// ========================================

async fn health(State(state): State<AppState>) -> Response {
    let ready = !state.worker.is_closed();

    let status = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    (
        status,
        Json(json!({

            "service": SERVICE_NAME,

            "status": if ready {
                "healthy"
            } else {
                "unhealthy"
            },

            "model_loaded": ready,

            "backend": MODEL_BACKEND,

            "uptime_seconds":
                state.metrics.uptime_seconds(),
        })),
    )
        .into_response()
}

// ========================================
// GET /model/info
// ========================================

async fn model_info(State(state): State<AppState>) -> Json<Value> {
    Json(json!({

        "model": MODEL_NAME,

        "backend": MODEL_BACKEND,

        "version": SERVICE_VERSION,

        "image_size": IMAGE_SIZE,

        "confidence_threshold":
            ((CONFIDENCE_THRESHOLD as f64) * 100.0)
            .round() / 100.0,

        "iou_threshold":
            ((IOU_THRESHOLD as f64) * 100.0)
            .round() / 100.0,

        "device": DEVICE,

        "model_loaded":
            !state.worker.is_closed(),
    }))
}

// ========================================
// GET /metrics
// ========================================

async fn metrics(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.metrics.snapshot())
}

// ========================================
// POST /predict
// ========================================

async fn predict(
    State(state): State<AppState>,

    multipart: Result<Multipart, MultipartRejection>,
) -> Response {
    state.metrics.prediction_started();

    let result = predict_inner(&state, multipart).await;

    if !result.status().is_success() {
        state.metrics.prediction_failed();
    }

    result
}

async fn predict_inner(
    state: &AppState,

    multipart: Result<Multipart, MultipartRejection>,
) -> Response {
    // Check inference worker availability

    if state.worker.is_closed() {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "Model is not ready");
    }

    // Parse multipart request

    let mut multipart = match multipart {
        Ok(value) => value,

        Err(_) => {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Missing or invalid file upload",
            );
        }
    };

    let mut image_bytes = None;

    // Locate the multipart field named "file"

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,

            Ok(None) => break,

            Err(error) => {
                return error_response(error.status(), "Invalid multipart request");
            }
        };

        if field.name() != Some("file") {
            continue;
        }

        // Validate image content type

        let content_type = field.content_type().unwrap_or("");

        if !matches!(content_type, "image/jpeg" | "image/png" | "image/webp") {
            return error_response(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "Unsupported image format",
            );
        }

        // Read image bytes

        let bytes = match field.bytes().await {
            Ok(bytes) => bytes,

            Err(error) => {
                return error_response(error.status(), "Unable to read uploaded image");
            }
        };

        // Enforce file size limit

        if bytes.len() > MAX_UPLOAD_SIZE {
            return error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Image exceeds maximum upload size",
            );
        }

        if bytes.is_empty() {
            return error_response(StatusCode::BAD_REQUEST, "Image is empty");
        }

        image_bytes = Some(bytes.to_vec());

        break;
    }

    let image_bytes = match image_bytes {
        Some(bytes) => bytes,

        None => {
            return error_response(StatusCode::UNPROCESSABLE_ENTITY, "Missing file field");
        }
    };

    // Create a dedicated response channel

    let (response_sender, response_receiver) = oneshot::channel();

    let job = InferenceJob {
        image_bytes,

        response: response_sender,
    };

    // Submit inference request

    match state.worker.try_send(job) {
        Ok(()) => {}

        Err(mpsc::error::TrySendError::Full(_)) => {
            return error_response(StatusCode::SERVICE_UNAVAILABLE, "Inference queue is full");
        }

        Err(mpsc::error::TrySendError::Closed(_)) => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "Inference worker is unavailable",
            );
        }
    }

    // Wait asynchronously for inference result

    match response_receiver.await {
        Ok(Ok(prediction)) => {
            state.metrics.prediction_success(&prediction);

            Json(prediction).into_response()
        }

        Ok(Err(InferenceError::InvalidImage(msg))) => error_response(StatusCode::BAD_REQUEST, &msg),

        Ok(Err(InferenceError::Internal(msg))) => {
            eprintln!("Inference error: {}", msg);

            error_response(StatusCode::INTERNAL_SERVER_ERROR, "Inference failed")
        }

        Err(_) => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "Inference worker disconnected",
        ),
    }
}

// ========================================
// HTTP monitoring middleware
// ========================================

async fn monitor_requests(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let started = Instant::now();

    state.metrics.http_started();

    let mut response = next.run(request).await;

    state
        .metrics
        .http_finished(response.status().as_u16() < 400);

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;

    if let Ok(value) = HeaderValue::from_str(&format!("{:.2}", elapsed_ms)) {
        response.headers_mut().insert("x-process-time-ms", value);
    }

    response
}

// ========================================
// Configure API routes
// ========================================

pub fn create_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(root))
        .route("/health", get(health))
        .route("/model/info", get(model_info))
        .route("/metrics", get(metrics))
        .route("/predict", post(predict))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_SIZE + 64 * 1024))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            monitor_requests,
        ))
        .with_state(state)
}
