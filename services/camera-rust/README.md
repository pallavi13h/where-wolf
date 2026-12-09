# Where-Wolf Rust camera · Milestone 1B

The [Milestones 2 and 3 guide](../../docs/milestones-2-3.md) covers the current root stack. Set `CAMERA_EVENT_WS_URL` to enable the bounded WebSocket publisher. `CAMERA_EVENT_MAX_AGE_SECONDS` controls the retention of unsent metadata. Root Compose configures both settings automatically.

The camera acquires 800 × 600 JPEGs, sends one multipart `file` per selected slot to the existing V3 `POST /predict` endpoint, and validates the V3 response. A monotonic 500 ms schedule advances past missed slots without replaying them. A single inference request can be in flight. Reqwest uses pooled internal HTTP connections with connection and request deadlines, and sends each request without retrying it.

The Rust service retains original JPEGs from successfully inferred frames. The in-memory buffer evicts the oldest entries at 32 frames, 8 MiB of JPEG data, or 90 seconds of age, whichever comes first. The reader bounds each JPEG at 1 MiB and the inference client bounds each response at 2 MiB. The buffer may cover only about 16 seconds at 2 FPS. A future event consumer should fetch and persist a confirmed photograph promptly. A frame's identity consists of the camera ID, a per-start session UUID and the scheduled slot. Slot gaps can represent missed or failed frames. JPEGs and session IDs are lost on service restart.

The HTTP backend uses Axum and a single-threaded Tokio runtime. Serde handles typed prediction validation and response serialization. UUID supplies restart-safe frame identities. The crate lockfile pins resolved versions. The existing [Python camera](../camera/) and [V3 contract](../../docs/v3-camera-contract.md) document the reference implementation and fallback.

## Pi camera backend

Direct Rust bindings through `libcamera-rs` are technically viable. They require a C++ bridge, `pkg-config`, platform-matched libcamera development headers and compatible generated controls. An in-process adapter would also own request/buffer lifecycle, pixel formats and JPEG encoding. The Raspberry Pi archive supplies its own libcamera and camera pipeline software. Matching these components is significant here because a Pi test unit is unavailable. The selected approach uses the companion `rpicam-vid` binary and matching Raspberry Pi libraries from Trixie. [Rust bindings and build requirements](https://github.com/lit-robotics/libcamera-rs) · [Generated controls and compatibility options](https://docs.rs/crate/libcamera/latest/source/Cargo.toml.orig) · [Raspberry Pi camera software](https://www.raspberrypi.com/documentation/accessories/camera-software.html)

Rust supervises a persistent `rpicam-vid` process with preview disabled, 2 FPS requested and quality 85. The helper flushes concatenated JPEGs to a private stdout pipe. Rust parses complete frames, checks their dimensions, discards a two-second warm-up, and shares only the latest unconsumed JPEG with the scheduler. EOF, malformed output and a five-second pipe stall trigger a restart with a one-second delay. A capture slot waits at most three seconds for a fresh frame, and the reported UTC millisecond timestamp is the time Rust received the JPEG. Physical sensor timing and effective capture cadence still need measurement. [MJPEG encoder](https://github.com/raspberrypi/rpicam-apps/blob/main/encoder/mjpeg_encoder.cpp) · [Pipe output and flushing](https://github.com/raspberrypi/rpicam-apps/blob/main/output/file_output.cpp)

The multi-stage Dockerfile cross-compiles on the build host and copies the stripped binary to Debian Trixie Slim. The runtime installs libcamera, its IPA modules and the matching `librpicam-app1` from signed repositories. Raspberry Pi's core package also ships Python utilities, so the build extracts its matching `rpicam-vid` executable and verifies shared-library resolution. The optional libav encoder, preview plugins, and Python imaging stack are outside the runtime dependency set.

The verified ARM64 build reported `rpicam-vid` v1.15.0 and libcamera v0.8.0+rpt20261104. Docker Desktop reported 48.1 MB of image content and 221 MB of disk usage, compared with 276 MB and 1.06 GB for the Milestone 1 Python camera image.

## Build and run the local ARM64 stack

Run from the repository root with Docker Desktop set to Linux containers and the original V3 image already loaded.

```bash
docker buildx build --platform linux/arm64 --load -t where-wolf/camera-rust:milestone-1b services/camera-rust
docker compose -f services/camera-rust/compose.yaml up -d
curl http://127.0.0.1:8002/health
docker compose -f services/camera-rust/compose.yaml down
```

The Milestone 1B Compose file uses fixture capture and publishes the camera port on loopback. Inference is reachable by its Compose service name. Both images are loaded locally and use `pull_policy: never`. Use `INFERENCE_TIMEOUT_SECONDS=45` for slow Docker Desktop ARM64 emulation. The image itself defaults to Pi mode. Platform-specific device mappings, the root production stack and offline packaging belong to subsequent milestones.

| Environment variable | Image default | Meaning |
|---|---|---|
| `CAMERA_MODE` | `pi` | Use `mock` to replay the bundled 800 × 600 quality-85 synthetic fixture. |
| `CAMERA_MOCK_JPEG` | Bundled fixture | Optional path to one existing 800 × 600 JPEG. Mount it read-only when testing in Docker. Its bytes are reused as-is. The repository's ignored `test.jpg` is a separate 537 × 800 V3 API fixture. |
| `CAMERA_ID` | `camera-1` | Frame metadata identifier. |
| `CAMERA_HOST`, `CAMERA_PORT` | `0.0.0.0`, `8002` | HTTP bind address. The image health check expects IPv4 loopback access. |
| `INFERENCE_URL` | `http://inference:8001/predict` | Internal V3 prediction endpoint. |
| `INFERENCE_TIMEOUT_SECONDS` | `3` | Total HTTP deadline in whole seconds, from 1 to 120. |
| `CAMERA_RPICAM_VID` | `rpicam-vid` | Optional path to the compatible capture helper. |

| Endpoint | Behavior |
|---|---|
| `GET /`, `GET /live` | Process liveness and service identity. |
| `GET /health` | 200 after recent successful capture and inference. Returns 503 while starting, after a failed frame, or when the most recent success is older than the inference timeout plus two seconds. |
| `GET /metrics` | Readiness snapshot with capture and inference failures, skipped slots, prediction request counts and buffer occupancy. An in-flight request increments `total` before it increments either outcome. |
| `GET /latest` | Latest retained successful result, with IDs, UTC milliseconds, full V3 prediction and `frame_path`. |
| `GET /frames/{session}/{slot}` | Original inference input as `image/jpeg`, or 404 for an unknown or evicted frame. |

Photo and prediction endpoints are intended for the private service network. The production dashboard will use confirmed event photographs. Temporal confirmation, WebSocket delivery and notification workers are subsequent milestones.

## Validation and comparison

```bash
cargo test --locked --manifest-path services/camera-rust/Cargo.toml
cargo clippy --locked --manifest-path services/camera-rust/Cargo.toml --all-targets -- -D warnings
python -B tests/integration/v3_smoke.py --docker --image test.jpg --expect-wolf
python -B tests/integration/camera_rust_smoke.py --compare-seconds 45
```

The Compose smoke test accepts `--jpeg <800x600-jpeg> --expect-wolf` to verify a known positive through the camera and V3. To use the local `test.jpg`, resize with aspect-ratio-preserving padding to 800 × 600 before running this check.

The comparison uses the same scene, resolution, schedule, inference image and warmed inference container. Python uses a test-only source adapter that decodes the shared JPEG to pixels. Its original encode, overlay and second encode still run. Rust uses the JPEG bytes directly. Neither workload has an MJPEG viewer. The comparison measures camera containers sequentially. Mean CPU comes from the change in cgroup v2 CPU usage divided by elapsed time, where 100% is one CPU core. Memory is the median of five working-set samples calculated as `memory.current - inactive_file`. A brief benchmark under Docker Desktop ARM64 emulation reflects both implementation and workload differences. The native Pi comparison must include each hardware acquisition path.

| Camera, ARM64 emulated on Docker Desktop | Window | Mean CPU | Working set, median (range) | Successful / failed frames | Reported skipped slots |
|---|---:|---:|---:|---:|---:|
| Rust | 45.2 s | 3.05% | 16.55 MiB (16.40–17.09) | 5 / 0 | 80 |
| Python | 45.2 s | 17.71% | 98.57 MiB (94.73–120.33) | 4 / 0 | 70 |

Emulated V3 inference limited throughput during both windows. Rust counts skipped slots at the start of the next attempt. Python records them after the attempt finishes, so an in-flight request can affect the count at the measurement boundary.

- [x] Run nine Rust tests, including HTTP integration, byte-identical retrieval, skip accounting, readiness, malformed responses, subprocess restart and shutdown.
- [x] Run Clippy on all targets with warnings denied.
- [x] Cross-build the Linux ARM64 image, check its runtime package list and start the two-service Compose stack.
- [x] Run the five original V3 API tests with the Wolf-positive fixture.
- [x] Run the Rust camera against the local V3 image and compare it with the Python reference under emulation.
- [x] Run a padded 800 × 600 copy of the known Wolf-positive fixture through Rust camera capture and V3. V3 returned Wolf at 0.8857 confidence, and the download matched the submitted JPEG byte for byte.
- [x] Run all eight Python fallback tests, including the live V3 integration in Docker.

An intermediate run found an unused Rust import and a shell syntax error in the simulated camera helper test. Both were corrected and the Rust suite and Clippy passed on rerun.

## Outstanding physical validation

- [ ] Enumerate the Pi 4's camera, media, subdevice and DMA devices and confirm supplemental groups for container UID 10002. Validate the minimum device mappings and any read-only udev access on Raspberry Pi OS Trixie.
- [ ] Check the actual sensor's 800 × 600 output, requested JPEG quality, exposure behavior at the selected framerate, sustained cadence, stale-frame recovery and graceful shutdown using CSI capture.
- [ ] Repeat paired native measurements with both camera implementations and the same V3 image. Record host CPU and temperature, per-container CPU and memory, successful requests, skipped slots and camera errors separately from historical research results.
