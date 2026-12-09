def prediction():
    return {
        "model": "YOLO26n",
        "backend": "rust-ncnn",
        "image_width": 800,
        "image_height": 600,
        "detection_count": 1,
        "inference_time_ms": 10.1,
        "total_latency_ms": 12.5,
        "detections": [{
            "class_id": 0,
            "class_name": "Wolf",
            "confidence": 0.8999,
            "bounding_box": {"x1": 350, "y1": 310, "x2": 520, "y2": 440},
        }],
    }
