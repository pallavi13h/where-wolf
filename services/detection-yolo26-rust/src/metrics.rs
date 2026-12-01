use serde::Serialize;

use std::sync::Mutex;
use std::time::Instant;

use crate::config::{MODEL_BACKEND, SERVICE_NAME};

use crate::inference::PredictionResponse;

#[derive(Debug, Default, Serialize, Clone)]
pub struct RequestCounters {
    pub total: u64,
    pub successful: u64,
    pub failed: u64,
}

#[derive(Default)]
struct MetricsData {
    http_requests: RequestCounters,

    predictions: RequestCounters,

    total_detections: u64,

    cumulative_inference_ms: f64,

    cumulative_latency_ms: f64,
}

#[derive(Serialize)]
pub struct MetricsResponse {
    pub service: String,

    pub backend: String,

    pub uptime_seconds: f64,

    pub http_requests: RequestCounters,

    pub predictions: RequestCounters,

    pub total_detections: u64,

    pub average_inference_time_ms: f64,

    pub average_latency_ms: f64,
}

pub struct Metrics {
    started_at: Instant,

    data: Mutex<MetricsData>,
}

fn round_two(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),

            data: Mutex::new(MetricsData::default()),
        }
    }

    pub fn uptime_seconds(&self) -> f64 {
        round_two(self.started_at.elapsed().as_secs_f64())
    }

    pub fn http_started(&self) {
        let mut data = self.data.lock().unwrap();

        data.http_requests.total += 1;
    }

    pub fn http_finished(&self, successful: bool) {
        let mut data = self.data.lock().unwrap();

        if successful {
            data.http_requests.successful += 1;
        } else {
            data.http_requests.failed += 1;
        }
    }

    pub fn prediction_started(&self) {
        let mut data = self.data.lock().unwrap();

        data.predictions.total += 1;
    }

    pub fn prediction_success(&self, prediction: &PredictionResponse) {
        let mut data = self.data.lock().unwrap();

        data.predictions.successful += 1;

        data.total_detections += prediction.detection_count as u64;

        data.cumulative_inference_ms += prediction.inference_time_ms;

        data.cumulative_latency_ms += prediction.total_latency_ms;
    }

    pub fn prediction_failed(&self) {
        let mut data = self.data.lock().unwrap();

        data.predictions.failed += 1;
    }

    pub fn snapshot(&self) -> MetricsResponse {
        let data = self.data.lock().unwrap();

        let count = data.predictions.successful as f64;

        let average_inference = if count > 0.0 {
            data.cumulative_inference_ms / count
        } else {
            0.0
        };

        let average_latency = if count > 0.0 {
            data.cumulative_latency_ms / count
        } else {
            0.0
        };

        MetricsResponse {
            service: SERVICE_NAME.into(),

            backend: MODEL_BACKEND.into(),

            uptime_seconds: self.uptime_seconds(),

            http_requests: data.http_requests.clone(),

            predictions: data.predictions.clone(),

            total_detections: data.total_detections,

            average_inference_time_ms: round_two(average_inference),

            average_latency_ms: round_two(average_latency),
        }
    }
}
