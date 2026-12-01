use serde::Deserialize;

use std::fs;
use std::path::Path;

use crate::config::{IMAGE_SIZE, MODEL_NAME};

#[derive(Debug, Deserialize)]
pub struct ModelMetadata {
    pub model: String,

    pub task: String,

    pub imgsz: Vec<u32>,

    pub stride: u32,

    pub end2end: bool,

    pub names: Vec<String>,
}

impl ModelMetadata {
    pub fn load(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path).map_err(|e| e.to_string())?;

        let metadata: Self = serde_json::from_str(&content).map_err(|e| e.to_string())?;

        // Validate model name

        if metadata.model != MODEL_NAME {
            return Err("Unexpected model name".into());
        }

        // Validate model task

        if metadata.task != "detect" {
            return Err("Model must be an object detector".into());
        }

        // Validate input resolution

        if metadata.imgsz.as_slice() != [IMAGE_SIZE, IMAGE_SIZE] {
            return Err("Unexpected model resolution".into());
        }

        // Validate number of classes

        if metadata.names.len() != 80 {
            return Err(format!(
                "Expected 80 classes, found {}",
                metadata.names.len()
            ));
        }

        // Validate output architecture

        if metadata.end2end {
            return Err("End-to-end models are not supported".into());
        }

        Ok(metadata)
    }

    pub fn class_name(&self, class_id: usize) -> Result<&str, String> {
        self.names
            .get(class_id)
            .map(String::as_str)
            .ok_or_else(|| format!("Unknown class ID: {}", class_id))
    }
}
