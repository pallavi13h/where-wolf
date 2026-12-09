# V3 inference and camera contract

## V3 image

Use the existing image `where-wolf/detection:0.7.0-wolf-v3-rust-ncnn` on
`linux/arm64`. The workspace archive `where-wolf-v3-arm64.tar` matched its
SHA-256 sidecar. Docker Desktop reported the OCI index digest below, which
matches the archive's `index.json`. The second digest identifies the ARM64
image configuration referenced by `manifest.json`.

| Artifact | SHA-256 |
|---|---|
| TAR | `563b5515d7d32fbd9da590b0793ca44b35aefd234551c80a75a315bed7d0944b` |
| OCI index | `d04a9905d9f469e3fc7ac2b0120e30a87a93df831c59a496ae798c58399ed4c2` |
| ARM64 configuration | `457650ac51eb47143036795e183ee569b8ab507557ace0eefafd1a0470774c85` |

## Inference HTTP API on port 8001

The service binds to `0.0.0.0` in the image. Its handled routes include
`X-Process-Time-Ms`, a decimal string with two digits after the decimal point.

| Method and path | Response |
|---|---|
| `GET /` | 200 JSON with `service` = `where-wolf-detection`, `version` = `0.7.0`, `model` = `YOLO26n`, `backend` = `rust-ncnn`, and `status` = `running` or `not_ready`. |
| `GET /health` | 200 when healthy, 503 when unhealthy. JSON includes `service`, `status` (`healthy` or `unhealthy`), boolean `model_loaded`, `backend`, and numeric `uptime_seconds`. |
| `GET /model/info` | 200 JSON with `model`, `backend`, `version`, `image_size` = 320, `confidence_threshold` = 0.25, `iou_threshold` = 0.45, `device` = `cpu`, and boolean `model_loaded`. |
| `GET /metrics` | 200 JSON with `service`, `backend`, `uptime_seconds`, `http_requests`, `predictions`, `total_detections`, `average_inference_time_ms`, and `average_latency_ms`. Both counter objects contain integer `total`, `successful`, and `failed`. |
| `POST /predict` | 200 JSON as shown below. Upload one image as multipart field `file`. Accepted MIME types are `image/jpeg`, `image/png`, and `image/webp`. Maximum image payload is 10 MiB. |

```json
{
  "model": "YOLO26n",
  "backend": "rust-ncnn",
  "image_width": 800,
  "image_height": 600,
  "detection_count": 1,
  "inference_time_ms": 105.12,
  "total_latency_ms": 137.56,
  "detections": [
    {
      "class_id": 0,
      "class_name": "Wolf",
      "confidence": 0.8999,
      "bounding_box": {"x1": 350.0, "y1": 310.0, "x2": 520.0, "y2": 440.0}
    }
  ]
}
```

Both dimensions and the detection count are integers. A successful empty frame
has `detection_count: 0` and `detections: []`. Class IDs are 0 Wolf, 1 Dog, and
2 Fox. Bounding boxes use floating-point coordinates in source-image pixels.
Latencies are in milliseconds. Each box and confidence refers to a detection
in the submitted frame.

Prediction errors return JSON with a `detail` string. The service uses 400 for
empty or invalid image data, 413 for a file above the upload limit, 415 for an
unsupported part type, 422 for a missing `file` part or invalid multipart
extractor input, 503 for unavailable inference or a full queue, and 500 for an
internal inference error. A multipart read failure can propagate its HTTP
status.

## Camera

The camera ports the capture, JPEG encoding, detection overlay, MJPEG framing,
and scheduler from `benchmarks/scripts/live_camera.py` and
`benchmarks/scripts/benchmark.py` at commit `92ac938`. The Pi adapter configures
Picamera2 for 800×600 RGB888 and keeps the two-second warm-up. Input and
annotated JPEGs use OpenCV quality 85. The mock adapter generates the same
frame dimensions and goes through the same encoding, inference, and overlay
path. It produces a labeled synthetic moving image.

The pipeline uses one inference request at a time and targets one scheduled
capture every 500 ms using a monotonic clock. Missed slots are counted and
skipped. A failed prediction is recorded, and the next scheduled frame can
recover. Capture timestamps are in UTC. The latest annotated JPEG is shared
with stream clients, with no per-client frame backlog.

| Setting | Default |
|---|---|
| `CAMERA_MODE` | `pi` (use `mock` for development) |
| `CAMERA_HOST` | `0.0.0.0` |
| `CAMERA_PORT` | `8002` |
| `INFERENCE_URL` | `http://inference:8001/predict` |
| `INFERENCE_TIMEOUT_SECONDS` | `3` |

`GET /` and `GET /stream` both serve annotated MJPEG as
`multipart/x-mixed-replace; boundary=frame`. `GET /health` returns JSON with
mode, frame dimensions, target FPS, successful/failed frame counters, skipped
slots, last attempted slot, last successful capture timestamp, and current
failure stage. It returns 503 during startup, after a failed frame, or when
the latest success has gone stale. Stream admission is capped at eight
viewers, with separate capacity for health requests.

## Milestone 1 checks

Run these checks from the repository root in Git Bash with a local virtual
environment active.

```bash
python -m pip install -r services/camera/requirements-dev.txt
(cd services/camera && python -B -m unittest discover -s tests -v)

# Use DOCKER_CONTEXT=desktop-linux if this context is not already active.
python -B tests/integration/v3_smoke.py --docker --camera
# With a known Wolf-positive JPEG, additionally exercise the returned box.
python -B tests/integration/v3_smoke.py --docker --image test.jpg --expect-wolf --camera
```

The standalone smoke run can generate its own PNG. It can also use
`--url http://127.0.0.1:8001` for an already running V3 instance. The Docker
mode requires the verified image in the local store. It publishes temporary
loopback ports and stops the disposable containers it started. If the
image is missing, verify the supplied TAR with its SHA-256 sidecar before
loading it. Check the existing tag's identity first if the tag is occupied.

Build the camera image independently in Docker Desktop.

```bash
docker buildx build --platform linux/arm64 --load \
  --tag where-wolf/camera:milestone-1 services/camera
docker image inspect --format '{{.Os}}/{{.Architecture}}' where-wolf/camera:milestone-1
python -B tests/integration/v3_smoke.py --docker \
  --camera-image where-wolf/camera:milestone-1
```

The container smoke test runs mock capture with the image's normal entry point
and checks Picamera2 import, health, and both MJPEG routes. It also samples the
camera container's CPU and memory in Docker Desktop.

The verified build reported `linux/arm64` and 275,869,261 bytes through
`docker image inspect`. With mock capture feeding the existing V3 image
under ARM64 emulation, three `docker stats --no-stream` samples of the camera
container were 30.65%, 0.04%, and 0.03% CPU and 85.02, 85.02, and 84.98 MiB of
memory. These are brief samples of the emulated camera workload. The
comparison against the E7 baseline requires the native run below.

## Validation checklist

- [x] Verify the existing Docker V3 image against the archive.
- [x] Record the V3 contract and smoke-test its HTTP endpoints.
- [x] Port the historical camera workflow and exercise it with mock capture.
- [x] Build the ARM64 camera image and check its imported Pi runtime,
  normal entry point, health, and MJPEG against the local V3 image.
- [ ] On the Pi, identify the actual camera/media devices and supplemental
  group permissions, then validate non-privileged Picamera2/libcamera capture,
  overlays and MJPEG using the deployment container.
- [ ] Repeat the 600-second native E7 workload with the camera service and
  later with the completed stack. Use the same V3 image and 800×600, 2 FPS
  settings. Record successful frames, skipped slots, and stream viewer
  counts alongside host CPU and used memory and per-service CPU and memory.
  Compare matching runs with no viewers and with one viewer to quantify
  camera and full-stack overhead. Keep the new measurements separate from
  the historical benchmark results.

Raspberry Pi documents Picamera2's dependency on a compatible system libcamera.
[Raspberry Pi camera software documentation](https://www.raspberrypi.com/documentation/accessories/camera-software.html)
