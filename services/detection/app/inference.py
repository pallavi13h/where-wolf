import time
import logging
from threading import Lock

import cv2
import numpy as np
from ultralytics import YOLO

from .config import (
    MODEL_PATH,
    MODEL_NAME,
    MODEL_BACKEND,
    IMAGE_SIZE,
    CONFIDENCE_THRESHOLD,
    IOU_THRESHOLD,
    DEVICE
)

logger = logging.getLogger(__name__)


class InferenceEngine:

    def __init__(self):
        self.model = None
        self.lock = Lock()

    def load_model(self):
        with self.lock:
            if self.model is not None:
                return

            if not MODEL_PATH.is_dir():
                raise FileNotFoundError(
                    f"Model directory not found: {MODEL_PATH}"
                )

            required_files = [
                "model.ncnn.bin",
                "model.ncnn.param",
                "metadata.yaml"
            ]

            for filename in required_files:
                if not (MODEL_PATH / filename).is_file():
                    raise FileNotFoundError(
                        f"Missing model file: {filename}"
                    )

            logger.info("Loading model from %s", MODEL_PATH)

            model = YOLO(
                str(MODEL_PATH),
                task="detect"
            )

            # Warm-up inference
            dummy_image = np.zeros(
                (IMAGE_SIZE, IMAGE_SIZE, 3),
                dtype=np.uint8
            )

            model.predict(
                source=dummy_image,
                imgsz=IMAGE_SIZE,
                device=DEVICE,
                rect=False,
                verbose=False
            )

            self.model = model

            logger.info("NCNN model loaded successfully")

    def is_ready(self):
        return self.model is not None

    def decode_image(self, image_bytes):
        if not image_bytes:
            raise ValueError("Empty image received")

        image_array = np.frombuffer(
            image_bytes,
            dtype=np.uint8
        )

        image = cv2.imdecode(
            image_array,
            cv2.IMREAD_COLOR
        )

        if image is None:
            raise ValueError("Invalid image received")

        return image

    def predict(self, image_bytes):
        if not self.is_ready():
            raise RuntimeError("Model is not loaded")

        start_time = time.perf_counter()

        image = self.decode_image(image_bytes)
        height, width = image.shape[:2]

        with self.lock:
            results = self.model.predict(
                source=image,
                imgsz=IMAGE_SIZE,
                conf=CONFIDENCE_THRESHOLD,
                iou=IOU_THRESHOLD,
                device=DEVICE,
                rect=False,
                verbose=False
            )

        result = results[0]
        detections = []

        if result.boxes is not None:
            for box in result.boxes:

                class_id = int(box.cls.item())
                confidence = float(box.conf.item())

                x1, y1, x2, y2 = box.xyxy[0].tolist()

                detections.append({
                    "class_id": class_id,
                    "class_name": result.names[class_id],
                    "confidence": round(confidence, 4),
                    "bounding_box": {
                        "x1": round(x1, 2),
                        "y1": round(y1, 2),
                        "x2": round(x2, 2),
                        "y2": round(y2, 2)
                    }
                })

        total_latency = (
            time.perf_counter() - start_time
        ) * 1000

        return {
            "model": MODEL_NAME,
            "backend": MODEL_BACKEND,
            "image_width": width,
            "image_height": height,
            "detection_count": len(detections),
            "inference_time_ms": round(
                float(result.speed["inference"]), 2
            ),
            "total_latency_ms": round(total_latency, 2),
            "detections": detections
        }


inference_engine = InferenceEngine()