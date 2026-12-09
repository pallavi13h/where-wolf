use axum::body::Bytes;
use reqwest::{Client, Url, multipart};
use serde::{Deserialize, Serialize};

use crate::{HEIGHT, WIDTH};

const MAX_RESPONSE: usize = 2 * 1024 * 1024;
const CLASS_NAMES: [&str; 3] = ["Wolf", "Dog", "Fox"];

#[derive(Debug, Deserialize, Serialize)]
pub struct Prediction {
    model: String,
    backend: String,
    image_width: u16,
    image_height: u16,
    detection_count: usize,
    inference_time_ms: f64,
    total_latency_ms: f64,
    detections: Vec<Detection>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Detection {
    class_id: usize,
    class_name: String,
    confidence: f64,
    bounding_box: BoundingBox,
}

#[derive(Debug, Deserialize, Serialize)]
struct BoundingBox {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Prediction {
    fn valid(&self) -> bool {
        self.model == "YOLO26n"
            && self.backend == "rust-ncnn"
            && (self.image_width, self.image_height) == (WIDTH, HEIGHT)
            && self.total_latency_ms.is_finite()
            && self.inference_time_ms >= 0.0
            && self.inference_time_ms <= self.total_latency_ms
            && self.detection_count == self.detections.len()
            && self.detections.iter().all(|detection| {
                let BoundingBox { x1, y1, x2, y2 } = detection.bounding_box;
                CLASS_NAMES.get(detection.class_id) == Some(&detection.class_name.as_str())
                    && (0.0..=1.0).contains(&detection.confidence)
                    && (0.0..=x2).contains(&x1)
                    && x2 <= f64::from(WIDTH)
                    && (0.0..=y2).contains(&y1)
                    && y2 <= f64::from(HEIGHT)
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PredictError {
    Timeout,
    Transport,
    HttpStatus,
    ResponseTooLarge,
    InvalidPrediction,
}

impl From<reqwest::Error> for PredictError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else {
            Self::Transport
        }
    }
}

pub async fn predict(client: &Client, url: &Url, jpeg: Bytes) -> Result<Prediction, PredictError> {
    let file = multipart::Part::stream_with_length(jpeg.clone(), jpeg.len() as u64)
        .file_name("frame.jpg")
        .mime_str("image/jpeg")
        .expect("static JPEG MIME type");
    let mut response = client
        .post(url.clone())
        .multipart(multipart::Form::new().part("file", file))
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(PredictError::HttpStatus);
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE as u64)
    {
        return Err(PredictError::ResponseTooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > MAX_RESPONSE - body.len() {
            return Err(PredictError::ResponseTooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    let result: Prediction =
        serde_json::from_slice(&body).map_err(|_| PredictError::InvalidPrediction)?;
    if !result.valid() {
        return Err(PredictError::InvalidPrediction);
    }
    Ok(result)
}
