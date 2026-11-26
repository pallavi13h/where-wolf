use crate::ncnn::InferenceOutput;
use crate::preprocessing::PreprocessedImage;

// pub const CONFIDENCE_THRESHOLD: f32 = 0.40;
// pub const IOU_THRESHOLD: f32 = 0.45;

use crate::config::{CONFIDENCE_THRESHOLD, IOU_THRESHOLD};

const NUM_CLASSES: usize = 80;
const MAX_DETECTIONS: usize = 300;

// Bounding box representation

#[derive(Debug, Clone, Copy)]
pub struct BoundingBox {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

// Object detection representation

#[derive(Debug, Clone)]
pub struct Detection {
    pub class_id: usize,
    pub confidence: f32,
    pub bounding_box: BoundingBox,
}

// Convert xywh to xyxy

fn xywh_to_xyxy(x: f32, y: f32, w: f32, h: f32) -> BoundingBox {
    BoundingBox {
        x1: x - w / 2.0,
        y1: y - h / 2.0,
        x2: x + w / 2.0,
        y2: y + h / 2.0,
    }
}

// Calculate Intersection over Union

fn calculate_iou(a: &BoundingBox, b: &BoundingBox) -> f32 {
    let intersection_x1 = a.x1.max(b.x1);
    let intersection_y1 = a.y1.max(b.y1);

    let intersection_x2 = a.x2.min(b.x2);
    let intersection_y2 = a.y2.min(b.y2);

    let intersection_width = (intersection_x2 - intersection_x1).max(0.0);

    let intersection_height = (intersection_y2 - intersection_y1).max(0.0);

    let intersection_area = intersection_width * intersection_height;

    let area_a = (a.x2 - a.x1).max(0.0) * (a.y2 - a.y1).max(0.0);

    let area_b = (b.x2 - b.x1).max(0.0) * (b.y2 - b.y1).max(0.0);

    let union_area = area_a + area_b - intersection_area;

    if union_area <= 0.0 {
        return 0.0;
    }

    intersection_area / union_area
}

// Class-aware Non-Maximum Suppression

fn non_maximum_suppression(mut candidates: Vec<Detection>) -> Vec<Detection> {
    // Sort by confidence, highest first

    candidates.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));

    let mut selected: Vec<Detection> = Vec::new();

    for candidate in candidates {
        let suppressed = selected.iter().any(|existing| {
            existing.class_id == candidate.class_id
                && calculate_iou(&existing.bounding_box, &candidate.bounding_box) > IOU_THRESHOLD
        });

        if !suppressed {
            selected.push(candidate);
        }

        if selected.len() >= MAX_DETECTIONS {
            break;
        }
    }

    selected
}

// Map bounding boxes to original image

fn reverse_letterbox(bbox: &BoundingBox, image: &PreprocessedImage) -> BoundingBox {
    let scale = image.scale;

    let pad_left = image.pad_left as f32;
    let pad_top = image.pad_top as f32;

    let width = image.original_width as f32;
    let height = image.original_height as f32;

    BoundingBox {
        x1: ((bbox.x1 - pad_left) / scale).clamp(0.0, width),

        y1: ((bbox.y1 - pad_top) / scale).clamp(0.0, height),

        x2: ((bbox.x2 - pad_left) / scale).clamp(0.0, width),

        y2: ((bbox.y2 - pad_top) / scale).clamp(0.0, height),
    }
}

// Complete post-processing pipeline

pub fn postprocess(
    output: &InferenceOutput,
    image: &PreprocessedImage,
) -> Result<Vec<Detection>, String> {
    if output.height != 4 + NUM_CLASSES
        || output.width != 2100
        || output.data.len() != output.width * output.height
    {
        return Err("Unexpected YOLO11n output shape".into());
    }

    let mut candidates = Vec::new();

    let num_predictions = output.width;

    // Process each candidate prediction

    for prediction in 0..num_predictions {
        let mut best_class = 0;

        let mut best_confidence = f32::NEG_INFINITY;

        // Find highest class confidence

        for class_id in 0..NUM_CLASSES {
            let index = (4 + class_id) * num_predictions + prediction;

            let score = output.data[index];

            if score.is_finite() && score > best_confidence {
                best_confidence = score;
                best_class = class_id;
            }
        }

        // Confidence filtering

        if best_confidence <= CONFIDENCE_THRESHOLD {
            continue;
        }

        // Extract bounding box coordinates

        let x = output.data[prediction];

        let y = output.data[num_predictions + prediction];

        let w = output.data[2 * num_predictions + prediction];

        let h = output.data[3 * num_predictions + prediction];

        // Reject invalid bounding boxes

        if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
            continue;
        }

        candidates.push(Detection {
            class_id: best_class,

            confidence: best_confidence,

            bounding_box: xywh_to_xyxy(x, y, w, h),
        });
    }

    // Remove overlapping duplicate detections

    let mut detections = non_maximum_suppression(candidates);

    // Convert coordinates to original image

    for detection in &mut detections {
        detection.bounding_box = reverse_letterbox(&detection.bounding_box, image);
    }

    Ok(detections)
}
