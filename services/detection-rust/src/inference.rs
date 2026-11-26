use serde::Serialize;

use std::time::Instant;

use crate::config::{Config, IMAGE_SIZE, MODEL_BACKEND, MODEL_NAME};

use crate::metadata::ModelMetadata;
use crate::ncnn::NcnnModel;

use crate::postprocessing::postprocess;
use crate::preprocessing::preprocess;

// ========================================
// API-compatible bounding box
// ========================================

#[derive(Debug, Serialize)]
pub struct BoundingBoxResponse {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

// ========================================
// API-compatible detection
// ========================================

#[derive(Debug, Serialize)]
pub struct DetectionResponse {
    pub class_id: usize,

    pub class_name: String,

    pub confidence: f64,

    pub bounding_box: BoundingBoxResponse,
}

// ========================================
// Complete prediction response
// ========================================

#[derive(Debug, Serialize)]
pub struct PredictionResponse {
    pub model: String,

    pub backend: String,

    pub image_width: u32,

    pub image_height: u32,

    pub detection_count: usize,

    pub inference_time_ms: f64,

    pub total_latency_ms: f64,

    pub detections: Vec<DetectionResponse>,
}

// ========================================
// Inference errors
// ========================================

#[derive(Debug)]
pub enum InferenceError {
    InvalidImage(String),

    Internal(String),
}

// ========================================
// Central inference engine
// ========================================

pub struct InferenceService {
    model: NcnnModel,

    metadata: ModelMetadata,
}

fn round_value(value: f64, decimals: i32) -> f64 {
    let multiplier = 10_f64.powi(decimals);

    (value * multiplier).round() / multiplier
}

impl InferenceService {
    pub fn new(config: &Config) -> Result<Self, String> {
        println!("Loading model metadata...");

        let metadata = ModelMetadata::load(&config.metadata_path())?;

        println!("Loaded {} object classes", metadata.names.len());

        println!("Model stride: {}", metadata.stride);

        // Resolve model file paths

        let param_path = config.param_path();

        let weights_path = config.weights_path();

        let param_path = param_path.to_str().ok_or("Invalid parameter file path")?;

        let weights_path = weights_path.to_str().ok_or("Invalid weights file path")?;

        // Load native NCNN model

        println!("Loading NCNN model...");

        let mut model = NcnnModel::load(param_path, weights_path)?;

        // Model warm-up

        println!("Warming up model...");

        let dummy_input = vec![0.0_f32; (3 * IMAGE_SIZE * IMAGE_SIZE) as usize];

        let output = model.infer(&dummy_input)?;

        if !output.data.iter().all(|value| value.is_finite()) {
            return Err("Invalid model warm-up output".into());
        }

        println!("Inference service ready");

        Ok(Self { model, metadata })
    }

    pub fn predict(&mut self, image_bytes: &[u8]) -> Result<PredictionResponse, InferenceError> {
        let total_start = Instant::now();

        // Validate input

        if image_bytes.is_empty() {
            return Err(InferenceError::InvalidImage("Image is empty".into()));
        }

        // Preprocessing

        let processed = preprocess(image_bytes).map_err(InferenceError::InvalidImage)?;

        // Neural network inference

        let inference_start = Instant::now();

        let output = self
            .model
            .infer(&processed.tensor)
            .map_err(InferenceError::Internal)?;

        let inference_time_ms = inference_start.elapsed().as_secs_f64() * 1000.0;

        // Post-processing

        let detections = postprocess(&output, &processed).map_err(InferenceError::Internal)?;

        // Convert to API response

        let mut response_detections = Vec::with_capacity(detections.len());

        for detection in detections {
            let class_name = self
                .metadata
                .class_name(detection.class_id)
                .map_err(InferenceError::Internal)?
                .to_string();

            let bbox = detection.bounding_box;

            response_detections.push(DetectionResponse {
                class_id: detection.class_id,

                class_name,

                confidence: round_value(detection.confidence as f64, 4),

                bounding_box: BoundingBoxResponse {
                    x1: round_value(bbox.x1 as f64, 2),

                    y1: round_value(bbox.y1 as f64, 2),

                    x2: round_value(bbox.x2 as f64, 2),

                    y2: round_value(bbox.y2 as f64, 2),
                },
            });
        }

        let total_latency_ms = total_start.elapsed().as_secs_f64() * 1000.0;

        // Return complete prediction

        Ok(PredictionResponse {
            model: MODEL_NAME.to_string(),

            backend: MODEL_BACKEND.to_string(),

            image_width: processed.original_width,

            image_height: processed.original_height,

            detection_count: response_detections.len(),

            inference_time_ms: round_value(inference_time_ms, 2),

            total_latency_ms: round_value(total_latency_ms, 2),

            detections: response_detections,
        })
    }
}
