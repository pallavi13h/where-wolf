# Where-Wolf — Engineering Instructions

## Project objective

Build a lightweight, containerized edge AI wildlife monitoring system with real-time observability, Telegram notifications and local speaker alerts.

The model development and hardware benchmarking phases are complete. The current development phase concerns application infrastructure only.

Rust is the primary backend implementation language across Where-Wolf. The production camera service, event manager, Telegram and speaker workers, and dashboard backend use Rust. The Python camera under `services/camera/` is the Milestone 1 reference and fallback. Keep Python, NumPy, OpenCV, and unnecessary GUI dependencies out of the default production deployment.

## Target environment

- Development machine: Windows, VS Code, Git Bash and Docker Desktop.
- Deployment machine: Raspberry Pi 4 Model B, 8 GB RAM.
- Operating system: Raspberry Pi OS, Debian Trixie ARM64.
- Deployment architecture: linux/arm64.
- Raspberry Pi static IP: 192.168.50.2.
- Existing Docker network: where-wolf-net.

## Existing inference service

Reuse the existing Docker image:

`where-wolf/detection:0.7.0-wolf-v3-rust-ncnn`

The model uses YOLO26n V3 with Rust and native NCNN.

Classes:
- 0: Wolf
- 1: Dog
- 2: Fox

Existing API:
- Port 8001
- GET /
- GET /health
- GET /model/info
- GET /metrics
- POST /predict
- Multipart image field: file

Inspect the existing implementation to determine the exact prediction response schema.

Do not modify, retrain or rebuild the inference model or inference container.

## Container architecture

Implement four independent services:

1. Camera service
2. Existing inference service
3. Event and alert manager
4. Dashboard service

The Rust camera service under `services/camera-rust/` must preserve the camera acquisition and prediction behavior compatible with V3. It may use a persistent Raspberry Pi camera helper for hardware acquisition.

Camera resolution: 800 x 600.

Target inference frequency: 2 FPS on a monotonic schedule with missed-slot skipping. Capture JPEGs at quality 85 where supported.

The camera service must automatically start under Docker Compose.

Keep a bounded buffer of original JPEGs for confirmed event photo retrieval. The Rust production camera serves health, metrics, and individual photos on port 8002. Continuous MJPEG streaming and continuous bounding-box rendering belong to the Python reference only.

## Communication architecture

- Camera to inference: existing HTTP REST API.
- Camera to event manager: persistent WebSocket connection.
- Event manager to dashboard: WebSocket.
- Dashboard backend to browser: WebSocket.
- Telegram worker to Telegram Bot API: HTTPS.
- Speaker worker to audio device: ALSA.
- Health checks: HTTP.

Do not introduce additional inference requests for dashboard or alert generation. Use bounded queues, buffers and image retention for the event and photo handoff.

Use bounded queues, connection timeouts and reconnection handling.

Camera processing must never wait for notification delivery.

## Dashboard requirements

Create a minimal, professional observability dashboard.

Display:

- Real-time host CPU utilization.
- Host memory consumption and capacity.
- Raspberry Pi CPU temperature.
- Rolling five-minute graphs for CPU, memory and temperature.
- Rolling five-minute wolf-positive frame count.
- Rolling five-minute confirmed wolf-event count.
- Recent detection events.
- Latest five confirmed wolf photographs with capture timestamps and confidence scores.
- Inference service health.
- Camera service health.
- Event manager health.
- Telegram notification status.
- Speaker status.
- Model information.

Expose the dashboard on port 8080.

Use Rust, Axum and Tokio for the backend.

Use vanilla HTML, CSS and JavaScript for the frontend.

The dashboard uses event metadata and event photographs. Live camera streaming is outside its scope.

Prefer native Canvas charts. If a chart library is necessary, bundle it locally.

Use a neutral background, compact metric cards, simple graphs and system fonts.

Do not use emojis, decorative graphics, animations, external fonts, external CDNs or heavy frontend frameworks.

Collect host metrics every second and retain a bounded rolling history of 300 samples.

Ensure metrics represent the Raspberry Pi host, rather than only the dashboard container. Use minimal read-only host filesystem mounts where necessary.

Unavailable metrics must be displayed as unavailable rather than fabricated.

## Event and alert manager

Implement Telegram and speaker notification workers inside a single independent container.

Both workers must execute asynchronously and independently.

The dashboard is an event consumer and must not be required for notifications.

Use Rust, Axum, Tokio, Serde and Reqwest.

Provide configurable defaults:

- Alert class: Wolf.
- Alert confidence threshold: 0.60.
- Required consecutive positive frames: 3.
- Telegram cooldown: 60 seconds.
- Speaker cooldown: 60 seconds.
- Telegram HTTP timeout: 5 seconds.
- Maximum Telegram notification attempts: 3.

Handle duplicate frames, missing frames, reconnects and expired events.

Distinguish confirmed detection events from individual positive frames. Do not claim to count unique animals without tracking.

Use bounded message queues and expose queue failures and notification errors.

## Telegram integration

Use the Telegram Bot API.

Read the bot token and chat ID from environment variables or local secret files.

Never commit credentials.

Support disabled, mock and enabled modes.

Send the original captured JPEG asynchronously with camera ID, timestamp, detection class and confidence. Automatic Telegram notifications are disabled by default.

Network failures must not block inference or speaker playback.

Implement bounded retries.

Redact secrets from logs.

## Speaker integration

Use ALSA and prerecorded WAV playback.

Support disabled, mock and enabled modes.

The speaker has not yet been purchased.

The application must work without physical audio hardware attached.

Make the ALSA output device configurable.

Provide an optional Docker Compose override for /dev/snd device access where necessary. Do not make absent audio hardware prevent the default deployment from starting.

Do not use privileged containers.

Automatic acoustic alerts must remain disabled by default.

## Docker Compose requirements

The complete infrastructure must start with:

`docker compose up -d`

All required services must start automatically.

No manual camera scripts, notification scripts or individual container startup commands are permitted during normal operation.

Use the existing inference image without rebuilding it.

Use service names for internal communication.

Preserve compatibility with the existing where-wolf-net network where appropriate.

Provide health checks, startup dependency handling and automatic restart policies.

Expose only necessary ports.

Do not mount the Docker socket.

Support offline Raspberry Pi deployment with locally loaded images.

Avoid mandatory image pulls at deployment time.

Provide:

- Root compose.yaml
- Dockerfiles for new services
- .env.example
- Appropriate .gitignore entries
- Local development configuration
- ARM64 build instructions
- Image export instructions
- Raspberry Pi deployment instructions
- Troubleshooting documentation

## Offline deployment packaging

Build new deployment images on the Windows development machine.

Target linux/arm64.

Reuse the existing ARM64 inference image.

Provide a script to export all required images into a single Docker image TAR archive.

Provide the Compose configuration and required deployment files separately or in a deployment bundle.

Include archive checksums.

After transferring and loading the images and performing initial hardware configuration, the Raspberry Pi must run the complete system using only docker compose up -d.

## Development and testing

The physical Raspberry Pi is currently disconnected.

Provide mock implementations for camera input, hardware metrics and speaker playback.

Support local functional testing without physical Raspberry Pi hardware.

Test:

- WebSocket ingestion and reconnection.
- Rolling five-minute data retention.
- Detection filtering and temporal confirmation.
- Alert cooldowns.
- Queue backpressure.
- Telegram failure isolation.
- Speaker failure isolation.
- Dashboard failure isolation.
- Camera and inference API compatibility.
- Docker Compose startup.
- ARM64 image architecture.

Do not claim physical hardware validation unless it has actually been performed.

## Research preservation

Do not modify historical benchmark data, research graphs, model training notebooks or completed research reports.

E7 and V3 are finalized for controlled demonstration purposes, not production-grade wildlife surveillance.

The model has not satisfied all original production accuracy acceptance criteria.

## Repository rules

- Work only inside the current development branch.
- Do not switch branches without approval.
- Do not commit, push, merge or create pull requests without approval.
- Do not delete existing files without justification.
- Do not expose secrets.
- Do not introduce paid cloud dependencies.
- Keep dependencies minimal.
- Preserve existing APIs.
- Report all test failures and unverified assumptions.

## Execution workflow

First inspect the repository and existing Docker images.

Identify reusable components and missing camera-side source files.

Produce an implementation plan and proposed file structure.

After approval, implement incrementally, run tests and resolve errors.

Maintain an implementation checklist and document outstanding hardware validation.

The final deliverable must be a working, lightweight, single-command Docker Compose deployment.
