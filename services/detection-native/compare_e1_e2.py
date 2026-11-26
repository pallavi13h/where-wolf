import json
import urllib.request
from pathlib import Path
import uuid

IMAGE_PATH = Path("test.jpg")

E1_URL = "http://127.0.0.1:9011/predict"
E2_URL = "http://127.0.0.1:8001/predict"


def predict(url, image_bytes):

    boundary = uuid.uuid4().hex

    header = (
        f"--{boundary}\r\n"
        'Content-Disposition: form-data; '
        'name="file"; filename="test.jpg"\r\n'
        "Content-Type: image/jpeg\r\n\r\n"
    ).encode()

    footer = f"\r\n--{boundary}--\r\n".encode()

    request = urllib.request.Request(
        url,
        data=header + image_bytes + footer,
        headers={
            "Content-Type":
                f"multipart/form-data; boundary={boundary}"
        },
        method="POST"
    )

    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)


image_bytes = IMAGE_PATH.read_bytes()

e1 = predict(E1_URL, image_bytes)
e2 = predict(E2_URL, image_bytes)


print("\nE1 RESULTS")
print(json.dumps(e1, indent=4))

print("\nE2 RESULTS")
print(json.dumps(e2, indent=4))


print("\nCOMPARISON")
print("-" * 50)

print("E1 backend:", e1["backend"])
print("E2 backend:", e2["backend"])

print("E1 detections:", e1["detection_count"])
print("E2 detections:", e2["detection_count"])

print("E1 inference:", e1["inference_time_ms"], "ms")
print("E2 inference:", e2["inference_time_ms"], "ms")

print("E1 total latency:", e1["total_latency_ms"], "ms")
print("E2 total latency:", e2["total_latency_ms"], "ms")

print("\nE1 detected objects:")

for detection in e1["detections"]:
    print(
        detection["class_name"],
        detection["confidence"],
        detection["bounding_box"]
    )

print("\nE2 detected objects:")

for detection in e2["detections"]:
    print(
        detection["class_name"],
        detection["confidence"],
        detection["bounding_box"]
    )


with open("comparison_results.json", "w") as file:
    json.dump(
        {"E1": e1, "E2": e2},
        file,
        indent=4
    )

print("\nResults saved to comparison_results.json")
