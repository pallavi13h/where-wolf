import json
import numpy as np

from app.postprocessing import postprocess


# Simulate the 84 x 2100 NCNN output
output = np.zeros(
    (84, 2100),
    dtype=np.float32
)

class_names = {
    i: f"class_{i}" for i in range(80)
}

class_names[0] = "person"
class_names[56] = "chair"


# Prediction 1: Person, 92% confidence
output[:4, 0] = [100, 120, 80, 100]
output[4, 0] = 0.92


# Prediction 2: Duplicate person, 81% confidence
output[:4, 1] = [103, 123, 80, 100]
output[4, 1] = 0.81


# Prediction 3: Low-confidence person
output[:4, 2] = [250, 200, 30, 40]
output[4, 2] = 0.25


# Prediction 4: Chair, overlapping with person
output[:4, 3] = [102, 122, 80, 100]
output[4 + 56, 3] = 0.88


detections = postprocess(
    output=output,
    class_names=class_names,
    scale=0.5,
    pad_x=0,
    pad_y=40,
    original_width=640,
    original_height=480,
    confidence_threshold=0.40,
    iou_threshold=0.45
)


print("Final detections:")
print(json.dumps(detections, indent=4))

print("\nDetection count:", len(detections))


assert len(detections) == 2

assert detections[0]["class_name"] == "person"
assert detections[0]["confidence"] == 0.92

assert detections[1]["class_name"] == "chair"
assert detections[1]["confidence"] == 0.88

assert detections[0]["bounding_box"] == {
    "x1": 120.0,
    "y1": 60.0,
    "x2": 280.0,
    "y2": 260.0
}

print("\nAll post-processing tests passed.")