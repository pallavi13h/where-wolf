import json
import logging
from pathlib import Path

import cv2

from app.inference import inference_engine

logging.basicConfig(level=logging.INFO)

IMAGE_PATH = Path("test.jpg")


# Load the model
print("Loading model...")

inference_engine.load_model()

assert inference_engine.is_ready()

print("Model ready.")


# Read the image
image_bytes = IMAGE_PATH.read_bytes()


# Perform object detection
result = inference_engine.predict(image_bytes)


# Display JSON response
print("\nPrediction results:")

print(json.dumps(result, indent=4))


# Validate basic response structure
required_fields = [
    "model",
    "backend",
    "image_width",
    "image_height",
    "detection_count",
    "inference_time_ms",
    "total_latency_ms",
    "detections"
]

for field in required_fields:
    assert field in result, f"Missing field: {field}"


assert result["detection_count"] == len(
    result["detections"]
)

assert result["inference_time_ms"] >= 0

assert result["total_latency_ms"] >= (
    result["inference_time_ms"]
)


# Load original image for visualization
image = cv2.imread(str(IMAGE_PATH))

if image is None:
    raise RuntimeError("Unable to load image")


# Draw detections
for detection in result["detections"]:

    box = detection["bounding_box"]

    x1 = int(box["x1"])
    y1 = int(box["y1"])
    x2 = int(box["x2"])
    y2 = int(box["y2"])

    label = (
        f"{detection['class_name']} "
        f"{detection['confidence']:.2f}"
    )

    cv2.rectangle(
        image,
        (x1, y1),
        (x2, y2),
        (0, 255, 0),
        2
    )

    cv2.putText(
        image,
        label,
        (x1, max(y1 - 10, 20)),
        cv2.FONT_HERSHEY_SIMPLEX,
        0.5,
        (0, 255, 0),
        2
    )


# Save annotated image
cv2.imwrite("e2_prediction.jpg", image)


print("\nDetection count:", result["detection_count"])

print(
    "Inference time:",
    result["inference_time_ms"],
    "ms"
)

print(
    "Total latency:",
    result["total_latency_ms"],
    "ms"
)

print("\nAnnotated image saved: e2_prediction.jpg")

print("\nNative inference smoke test passed.")