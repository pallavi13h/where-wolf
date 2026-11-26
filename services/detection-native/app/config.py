import os
from pathlib import Path

# Base directory
BASE_DIR = Path(__file__).resolve().parent.parent

# Service configuration
SERVICE_NAME = "where-wolf-detection"
SERVICE_VERSION = "0.2.0"

# Model configuration
MODEL_NAME = "YOLO11n"
MODEL_BACKEND = "native-ncnn"

MODEL_PATH = Path(
    os.getenv(
        "MODEL_PATH",
        str(BASE_DIR / "models" / "yolo11n_ncnn_model")
    )
)

# Inference configuration
IMAGE_SIZE = int(os.getenv("IMAGE_SIZE", "320"))

CONFIDENCE_THRESHOLD = float(
    os.getenv("CONFIDENCE_THRESHOLD", "0.40")
)

IOU_THRESHOLD = float(
    os.getenv("IOU_THRESHOLD", "0.45")
)

DEVICE = "cpu"

# API configuration
HOST = os.getenv("HOST", "0.0.0.0")
PORT = int(os.getenv("PORT", "8001"))