use std::env;
use std::path::PathBuf;

pub const SERVICE_NAME: &str = "where-wolf-detection";

pub const SERVICE_VERSION: &str = "0.6.0";

pub const MODEL_NAME: &str = "YOLO26n";

pub const MODEL_BACKEND: &str = "rust-ncnn";

pub const DEVICE: &str = "cpu";

pub const IMAGE_SIZE: u32 = 320;

pub const CONFIDENCE_THRESHOLD: f32 = 0.40;

pub const IOU_THRESHOLD: f32 = 0.45;

pub const MAX_UPLOAD_SIZE: usize = 10 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,

    pub port: u16,

    pub model_dir: PathBuf,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());

        let port = env::var("PORT")
            .unwrap_or_else(|_| "8001".to_string())
            .parse::<u16>()
            .map_err(|e| e.to_string())?;

        let model_dir =
            env::var("MODEL_PATH").unwrap_or_else(|_| "models/yolo26n_ncnn_model".to_string());

        Ok(Self {
            host,

            port,

            model_dir: PathBuf::from(model_dir),
        })
    }

    pub fn param_path(&self) -> PathBuf {
        self.model_dir.join("model.ncnn.param")
    }

    pub fn weights_path(&self) -> PathBuf {
        self.model_dir.join("model.ncnn.bin")
    }

    pub fn metadata_path(&self) -> PathBuf {
        self.model_dir.join("metadata.json")
    }
}
