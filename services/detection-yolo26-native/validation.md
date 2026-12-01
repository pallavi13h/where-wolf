# Experiment E4 — Validation Report

## Architecture

- Model: YOLO26n
- Language: Python
- Inference engine: Direct NCNN
- NCNN version: 1.0.20261020
- API framework: FastAPI
- Service version: 0.4.0
- Target architecture: Linux ARM64
- Docker image: where-wolf/detection:0.4.0-yolo26-native-ncnn

## Model Configuration

| Parameter | Value |
|---|---|
| Dataset | COCO128 |
| Training epochs | 20 |
| Input tensor | (3, 320, 320) |
| Output tensor | (84, 2100) |
| Data type | Float32 |
| Classes | 80 |
| End-to-end detection | Disabled |
| External NMS | Enabled |
| Confidence threshold | 0.40 |
| IoU threshold | 0.45 |

## Native Inference Validation

| Test | Result |
|---|---|
| Model loading | Passed |
| Model warm-up | Passed |
| Input tensor validation | Passed |
| Output tensor validation | Passed |
| Preprocessing | Passed |
| Synthetic post-processing | Passed |
| Native inference smoke test | Passed |
| Automated API integration tests | 9/9 passed |

## Dependency Validation

The following packages were confirmed absent from the
lightweight local inference environment:

- PyTorch
- Torchvision
- Ultralytics

The production Dockerfile also verifies their absence.

## Reference Prediction Validation

The native NCNN implementation was compared against
Ultralytics using the same exported YOLO26n NCNN model.

Both implementations returned zero detections on an
image containing wood textures and no recognizable
target objects.

Negative-image agreement was established.

Positive-detection numerical equivalence, including
confidence scores and bounding-box coordinates,
remains unverified.

## Production Container Validation

The production Docker image was successfully built
for Linux ARM64 and executed locally through emulation.

| Endpoint | Result |
|---|---|
| GET / | Passed |
| GET /health | Passed |
| GET /model/info | Passed |
| POST /predict | Passed |
| GET /metrics | Passed |

## Real-Image Inference

An 800 x 500 image containing a car, people and
bicycles was submitted to the production detection API.

| Object | Class ID | Confidence |
|---|---|---|
| Car | 2 | 0.8950 |
| Person | 0 | 0.8911 |
| Person | 0 | 0.8599 |
| Bicycle | 1 | 0.8550 |

Total detections: 4

Production prediction requests: 2

Successful prediction requests: 2

Failed prediction requests: 0

## Docker Image

- Target platform: linux/arm64
- Reported local content size: 216 MB
- Execution device: CPU

Final unpacked Docker disk usage will be measured
on the Raspberry Pi.

## Experimental Limitations

- COCO128 is a demonstration training dataset.
- Training configurations differ slightly from YOLO11n.
- Positive-image numerical equivalence against
  Ultralytics remains unverified.
- Real-image inference validation is not a
  dataset-level accuracy evaluation.
- Local ARM64 emulation timings are excluded from
  Raspberry Pi performance comparisons.
- Raspberry Pi resource and latency benchmarks
  remain pending.

## Conclusion

The YOLO26n native Python NCNN inference service
has successfully passed functional validation.

The existing Where-Wolf API contract has been preserved
without introducing PyTorch or Ultralytics as
production dependencies.

The implementation is ready for Raspberry Pi
deployment and hardware benchmarking.
