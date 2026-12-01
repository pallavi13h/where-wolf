import json
from pathlib import Path

from ultralytics import YOLO

MODEL_PATH = Path("models/yolo26n_ncnn_model")
IMAGE_PATH = Path("test.jpg")

model = YOLO(
    str(MODEL_PATH),
    task="detect"
)

results = model.predict(
    source=str(IMAGE_PATH),
    imgsz=320,
    conf=0.40,
    iou=0.45,
    device="cpu",
    rect=False,
    agnostic_nms=False,
    verbose=False
)

detections = []

for result in results:

    for box in result.boxes:

        class_id = int(box.cls.item())

        x1, y1, x2, y2 = box.xyxy[0].tolist()

        detections.append({
            "class_id": class_id,
            "class_name": result.names[class_id],
            "confidence": round(box.conf.item(), 4),
            "bounding_box": {
                "x1": round(x1, 2),
                "y1": round(y1, 2),
                "x2": round(x2, 2),
                "y2": round(y2, 2)
            }
        })

output = {
    "model": "YOLO26n",
    "backend": "ultralytics-ncnn-reference",
    "detection_count": len(detections),
    "detections": detections
}

print(json.dumps(output, indent=4))

Path("reference_predictions.json").write_text(
    json.dumps(output, indent=4),
    encoding="utf-8"
)