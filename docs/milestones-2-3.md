# Where-Wolf · Milestones 2 and 3

These instructions describe the three-service Milestone 3 release. Use the Compose files from its existing deployment bundle to run that release. The repository root now includes the [Milestone 4 dashboard](milestone-4-dashboard.md).

The stack uses the Rust camera, the existing V3 inference image and the Rust event manager. On the private Compose network the camera makes one multipart V3 prediction per sampled frame and publishes metadata to the event manager. The manager serves the future dashboard interface and independently runs the Telegram and ALSA workers. The bundled Compose configuration defaults to JPEG fixture capture and disabled notifications.

The manager runs on a single-threaded Tokio runtime with Axum HTTP and WebSockets, Serde, and Reqwest with Rustls for Telegram HTTPS. The multi-stage image includes Debian's `aplay` for optional sound output. Gallery storage uses JPEG files and a small JSON catalog on the named volume.

## Build and run

Run from the repository root with Docker Desktop set to Linux containers and the original ARM64 V3 image loaded. The final image tags are required locally because Compose uses `pull_policy: never`.

```bash
docker buildx build --platform linux/arm64 --load -t where-wolf/camera-rust:milestone-3 services/camera-rust
docker buildx build --platform linux/arm64 --load -t where-wolf/event-manager:milestone-3 services/event-manager
docker compose up -d
```

For local HTTP inspection, start with `docker compose -f compose.yaml -f compose.local.yaml up -d`. The override publishes camera port 8002 and event-manager port 8003 on loopback. V3 stays internal. On Docker Desktop ARM64 emulation, set `INFERENCE_TIMEOUT_SECONDS=45` and `FRAME_MAX_AGE_SECONDS=45` if model responses exceed the defaults. Emulation can skip many scheduled slots, so a smoke run deliberately sets `ALERT_CONSECUTIVE_FRAMES=1` for the real model path. The default three-frame rule is exercised with fast HTTP and WebSocket fixtures.

## Camera and confirmation protocol

The camera uses a 16-message queue and one reconnecting WebSocket. Send and connect operations have deadlines. Queue saturation drops new messages and exposes the drop count on camera `/metrics`. Stale queued messages are discarded using `CAMERA_EVENT_MAX_AGE_SECONDS`. The event manager uses gaps in the scheduled slot sequence to reset confirmation. A successful socket write has no delivery acknowledgement. After reconnection a missing message is detected from the next observed slot.

Version 1 text messages on `/ws/camera` have fields `version`, `kind` and `frame`. Both kinds carry `camera_id`, `session_id` as a UUID, `slot` and `captured_at_unix_ms`. The `success` kind carries the validated V3 `prediction`, including detection class, confidence and bounding boxes. An empty detection list is a valid successful frame. The `failed` kind carries `failure` set to `capture` or `inference`. A capture failure uses the attempted slot time. The manager accepts one configured camera ID and derives JPEG paths from validated session IDs and slots at the configured camera origin.

The default rule confirms Wolf once per uninterrupted run after three qualifying frames at or above 0.60, using the highest scoring qualifying detection on the confirming frame. Empty, below-threshold, failed, expired, missing or out-of-order frames break the run. Duplicate slots are ignored. A new capture session resets confirmation. The statistic counts confirmed sequences and positive frames. Individual animal identity is outside this protocol. The five-minute counters use monotonic receipt-time buckets and reset when the event manager restarts.

The photo worker fetches an original JPEG only for a confirmed event. It limits each JPEG to 1 MiB and retains up to five successfully fetched photos in the `event-gallery` volume, with timestamps, confidence, event IDs, and delivery status. The manifest is replaced atomically. During replacement the worker may briefly hold one additional photo on disk. A missing capture is marked unavailable and the event still appears in recent metadata. Upon restart the catalog restores retained photos and their statuses. Pending deliveries are marked interrupted, and completed jobs are never replayed. A recent retained event can prevent immediate reconfirmation when the same session resumes at the next contiguous slot. A gap during downtime still breaks the run.

## Notification settings

Both workers accept `disabled`, `mock` and `enabled`. Each has a four-job queue and a separate monotonic cooldown. The photo queue holds eight jobs and the recent event history holds 64 records. Notification failures and queue drops appear on `/notifications` and in event metadata. Jobs have a capture-relative alert age limit, independent of gallery retention.

- Telegram uses HTTPS multipart `sendPhoto` with the stored JPEG, camera ID, UTC timestamp, class and confidence. Missing photos or an explicit photo rejection can use `sendMessage`. Attempts are bounded and apply backoff for network and server failures or Telegram rate limits. A lost response can make delivery ambiguous, so Telegram retries can duplicate delivery. A mock HTTP endpoint can be configured with `TELEGRAM_MOCK_URL` for local tests. [Telegram Bot API](https://core.telegram.org/bots/api#sendphoto)
- For Compose, put the bot token and chat ID in separate files readable by container UID 10003 and include `compose.telegram.yaml`. Set `TELEGRAM_MODE=enabled` only when intentionally enabling alerts. Direct launches also accept `TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID`, and their corresponding `_FILE` settings. Keep credential files outside version control.
- For the speaker, include `compose.audio.yaml` on the Pi and set `ALSA_AUDIO_GID` and `SPEAKER_HOST_WAV` to the host audio group and chosen WAV file. Set `SPEAKER_ALSA_DEVICE` if needed and `SPEAKER_MODE=enabled` when ready. Enabled playback invokes `aplay` with a timeout. The default and mock modes start without `/dev/snd`.

The supplied `.env.example` lists the main adjustable settings. Direct service launches can also set `EVENT_BIND`, `EVENT_GALLERY_DIR`, and `CAMERA_PHOTO_ORIGIN`.

## Dashboard interface

| Route | Response |
|---|---|
| `GET /health` | Service status, active and total camera connections, ingestion and media counters. |
| `GET /stats` | Rolling five-minute positive-frame and confirmed-event totals. |
| `GET /events` | Recent confirmed metadata, newest first. |
| `GET /photos` | Up to five retained photograph records, newest first. |
| `GET /photos/{id}` | Original JPEG with no-store caching, or 404 after eviction or failure. |
| `GET /notifications` | Per-worker mode, queue outcomes, attempts and last delivery status. |
| `WS /ws/events` | Version 1 initial `snapshot`, then `event` upserts by event ID, `gallery` replacements and 1 Hz `stats` updates with health and notification status. A lagged subscriber receives a fresh snapshot. |

These are internal APIs. The optional local override binds them to loopback for testing. The dashboard frontend is a subsequent milestone.

The `/photos` list represents current gallery membership. An older record in `/events` can still report that its photograph was originally retrieved after that JPEG has been evicted.

## ARM64 export and Pi setup

From the development repository, run:

```bash
python -B infrastructure/raspberry-pi/export-milestone-3.py
```

Transfer the files from `docker-images/milestone-3/` to the Pi. The export validates that the TAR contains the three expected Linux ARM64 tags and records its SHA-256 checksum. On the Pi, use:

```bash
sha256sum -c where-wolf-milestone-3-arm64.tar.sha256
docker load --input where-wolf-milestone-3-arm64.tar
docker compose up -d
```

This sequence starts mock capture using only locally loaded images. For CSI capture, first verify camera enumeration on the Pi with `rpicam-vid --list-cameras`, identify the media/video/subdevice and DMA nodes used by libcamera, and use `stat -c '%g %n' /dev/video* /dev/media*` to check ownership. Copy and edit the example Pi override, restricting mappings to the discovered devices and group IDs. Set `COMPOSE_FILE=compose.yaml:compose.pi.yaml` in the Pi's local `.env` and add the notification overrides if required. To attach to the existing `where-wolf-net`, locally configure Compose's default network as external with that name. After setup the same `docker compose up -d` starts the configured stack.

For camera health failures inspect `docker compose logs camera inference`. For missed WebSocket deliveries compare camera `/metrics` with the manager's counters. A new Compose project name uses a different gallery volume. Use `docker compose down` without `-v` to preserve the gallery.

## Verification

```bash
cargo test --locked --manifest-path services/event-manager/Cargo.toml
cargo test --locked --manifest-path services/camera-rust/Cargo.toml
python -B tests/integration/event_manager_smoke.py --jpeg /path/to/800x600-wolf.jpg
```

- [x] Run nine Rust camera tests, five event-manager tests and Clippy on both crates. Event-manager coverage includes WebSocket reconnection, confirmation and frame expiry, five-photo eviction and restart persistence, cooldowns, mock Telegram upload, speaker mock, failures and queue backpressure.
- [x] Run the ARM64 Compose smoke test with real V3, a Wolf-positive JPEG and notification mocks. V3 returned Wolf at 0.8857 confidence. The gallery served a byte-identical JPEG. Restart preserved the gallery and the camera publisher reconnected. Reading the gallery with the camera stopped left the V3 prediction counter unchanged.
- [x] Generate the offline three-image TAR, validate its Linux ARM64 manifests and independently verify the SHA-256 checksum. The TAR is 79,404,032 bytes.
- [ ] Validate non-privileged CSI capture, native throughput and resource use, and optional ALSA playback on the actual Pi. Live Telegram delivery also requires credentials and connectivity.

Docker Desktop reported 37 MB of image content and 161 MB on disk for `where-wolf/event-manager:milestone-3`. The updated Rust camera image used 48.2 MB of content and 221 MB on disk.

A 15.2-second Docker Desktop ARM64 emulation sample measured 4.45% mean CPU for the event manager, where 100% is one CPU core. Its working set was 19.89 MiB median across three cgroup samples, ranging from 19.55 to 23.57 MiB. The measurement covered mock notification modes with V3 connected and one successful camera frame received during the window. Native Pi performance and memory under sustained alert load remain unmeasured.

The initial Compose run passed capture and notification checks, then its restart check was interrupted because the harness polled the old ephemeral port. The harness now re-reads the port after restarting, and the full smoke test passed on rerun.
