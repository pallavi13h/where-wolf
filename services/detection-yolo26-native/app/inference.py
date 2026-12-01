import time
import logging
from threading import Lock

import cv2
import ncnn
import numpy as np
import yaml

from .preprocessing import preprocess
from .postprocessing import postprocess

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
        self.class_names = {}
        self.lock = Lock()

        self.input_name = "in0"
        self.output_name = "out0"

    def load_model(self):

        with self.lock:

            if self.model is not None:
                return

            if str(DEVICE).lower() != "cpu":
                raise ValueError(
                    "Native NCNN currently supports CPU inference only"
                )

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

            logger.info(
                "Loading native NCNN model from %s",
                MODEL_PATH
            )

            # Load model metadata
            with open(
                MODEL_PATH / "metadata.yaml",
                "r",
                encoding="utf-8"
            ) as file:

                metadata = yaml.safe_load(file)

            names = metadata["names"]

            if isinstance(names, dict):
                self.class_names = {
                    int(key): str(value)
                    for key, value in names.items()
                }
            else:
                self.class_names = {
                    index: str(name)
                    for index, name in enumerate(names)
                }

            if not self.class_names or set(self.class_names) != set(
                range(len(self.class_names))
            ):
                raise ValueError("Invalid model class mapping")

            model_size = metadata.get("imgsz")

            if model_size != [IMAGE_SIZE, IMAGE_SIZE]:
                raise ValueError(
                    f"Model resolution mismatch: {model_size}"
                )

            if metadata.get("end2end", False):
                raise ValueError(
                    "End-to-end models are not supported by this inference pipeline"
                )

            logger.info(
                "Loaded %d class names",
                len(self.class_names)
            )

            # Initialize NCNN network
            net = ncnn.Net()

            # CPU inference only
            net.opt.use_vulkan_compute = False

            # Load model architecture
            param_status = net.load_param(
                str(MODEL_PATH / "model.ncnn.param")
            )

            if param_status != 0:
                raise RuntimeError(
                    "Failed to load NCNN parameters"
                )

            # Load trained weights
            model_status = net.load_model(
                str(MODEL_PATH / "model.ncnn.bin")
            )

            if model_status != 0:
                raise RuntimeError(
                    "Failed to load NCNN weights"
                )

            # Warm-up inference
            logger.info("Performing model warm-up")

            dummy_image = np.zeros(
                (IMAGE_SIZE, IMAGE_SIZE, 3),
                dtype=np.uint8
            )

            tensor, _, _, _ = preprocess(
                dummy_image,
                IMAGE_SIZE
            )

            output = self._run_inference(net, tensor)

            expected_shape = (
                4 + len(self.class_names),
                2100
            )

            if output.shape != expected_shape:
                raise RuntimeError(
                    f"Unexpected model output: {output.shape}"
                )

            # Publish the model only after successful warm-up
            self.model = net

            logger.info(
                "Model output shape: %s",
                output.shape
            )

            logger.info(
                "Native NCNN model loaded successfully"
            )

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

    def _run_inference(self, model, tensor):

        # Convert NumPy tensor into NCNN format
        input_tensor = ncnn.Mat(tensor)

        # Create an extractor for this inference
        extractor = model.create_extractor()

        input_status = extractor.input(
            self.input_name,
            input_tensor
        )

        if input_status != 0:
            raise RuntimeError(
                "Failed to supply NCNN input"
            )

        output_status, output_tensor = extractor.extract(
            self.output_name
        )

        if output_status != 0:
            raise RuntimeError(
                "NCNN inference failed"
            )

        # Copy output before the extractor is released
        output = np.array(
            output_tensor,
            dtype=np.float32,
            copy=True
        )

        return output

    def predict(self, image_bytes):

        if not self.is_ready():
            raise RuntimeError("Model is not loaded")

        start_time = time.perf_counter()

        # Phase 1: Decode the image
        image = self.decode_image(image_bytes)

        height, width = image.shape[:2]

        # Phase 2: Preprocessing
        tensor, scale, pad_x, pad_y = preprocess(
            image,
            IMAGE_SIZE
        )

        # Phase 3: Direct NCNN inference
        with self.lock:

            inference_start = time.perf_counter()

            output = self._run_inference(
                self.model,
                tensor
            )

            inference_time = (
                time.perf_counter() - inference_start
            ) * 1000

        # Phase 4: Post-processing
        detections = postprocess(
            output=output,
            class_names=self.class_names,
            scale=scale,
            pad_x=pad_x,
            pad_y=pad_y,
            original_width=width,
            original_height=height,
            confidence_threshold=CONFIDENCE_THRESHOLD,
            iou_threshold=IOU_THRESHOLD
        )

        total_latency = (
            time.perf_counter() - start_time
        ) * 1000

        # Preserve the existing E1 API response structure
        return {
            "model": MODEL_NAME,
            "backend": MODEL_BACKEND,
            "image_width": width,
            "image_height": height,
            "detection_count": len(detections),
            "inference_time_ms": round(
                inference_time, 2
            ),
            "total_latency_ms": round(
                total_latency, 2
            ),
            "detections": detections
        }


inference_engine = InferenceEngine()