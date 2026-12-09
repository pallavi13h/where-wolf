# Where-Wolf · Milestone 4 dashboard

The fourth service serves the observability dashboard and forwards existing event manager data. It runs with the approved V3 inference, Rust camera and event manager images. Dashboard traffic uses port 8080, published on loopback by default. Camera, inference and event manager traffic uses the private Compose network. Telegram and speaker alerts default to disabled.

## Run the four-service stack

Load the previously built V3, camera and event manager images before starting. Build the dashboard from the repository root.

```bash
docker buildx build --platform linux/arm64 --load -t where-wolf/dashboard:milestone-4 services/dashboard
docker compose up -d
```

Open [Where-Wolf](http://127.0.0.1:8080). The default stack shows labeled mock host metrics and uses the bundled camera mock. The dashboard renders an empty gallery until the manager has confirmed photos. `compose.local.yaml` additionally publishes the camera and event manager APIs on loopback.

## Data and delivery

The dashboard's single-threaded Tokio runtime serves Axum HTTP and WebSockets. The backend subscribes to the event manager's existing `/ws/events` stream and checks camera and inference health every ten seconds with two-second HTTP deadlines. An event stream that stops producing messages for six seconds becomes stale. HTTP and WebSocket connections recover automatically when the upstream services restart.

The Raspberry Pi metrics sampler reads aggregate CPU counters and computes the change between consecutive readings. Idle includes iowait and the guest counters are omitted from the sum because they are already represented in user and nice time. Memory used is `MemTotal - MemAvailable`. Temperature is read from the Linux thermal file in millidegrees Celsius. Invalid or absent readings travel as null values and the charts show gaps. CPU utilization also starts unavailable until a second valid counter sample is present. [Linux proc documentation](https://docs.kernel.org/6.1/filesystems/proc.html) · [Linux thermal interface](https://docs.kernel.org/driver-api/thermal/sysfs-api.html)

The sampler uses a monotonic one-second timer and retains at most 300 timestamped samples inside the last five minutes. Browser WebSockets receive a snapshot at connection and then individual samples, service and worker changes, and gallery updates. If a browser falls behind the bounded outbound queue, it receives a fresh snapshot. Detection charts show the event manager's rolling totals as sampled by the dashboard. The history starts when the dashboard starts and rebuilds after a dashboard restart. The gallery belongs to the event manager's persistent volume and is independent of that history.

The vanilla frontend uses native Canvas and keeps gallery elements keyed by event UUID. Same-origin `/api/photos/{id}` URLs proxy only gallery entries from the event manager. A successful response contains the original JPEG bytes and permits private browser caching for one day. Error responses are uncached and show a retry control. The proxy admits up to eight downloads and fetches at most four from the event manager at once, so a cold five-photo gallery can briefly queue a request. The dashboard performs health checks, telemetry forwarding, and gallery reads without calling V3's prediction endpoint.

## Native Pi configuration

Use the Pi override with the camera device mappings discovered on the deployment host. Its dashboard section selects host metrics and binds only the host's `/proc/stat` and `/proc/meminfo` files read-only. The thermal path defaults to `/sys/class/thermal/thermal_zone0/temp` through the container's read-only sysfs view. Verify the thermal zone type on the deployed Pi and set `DASHBOARD_THERMAL_PATH` to the CPU sensor path if needed. If the sensor is invisible in the container, bind the verified temperature file read-only at a dedicated path and use that path in the override.

Set `DASHBOARD_HOST_BIND` to the Pi's interface address when dashboard access from the deployment LAN is required. `DASHBOARD_PORT` defaults to 8080. Add the hardware override to the Pi's `COMPOSE_FILE` setting. After the images are loaded and that configuration is in place, the startup command is `docker compose up -d`.

## Local verification

```bash
cargo test --locked --manifest-path services/dashboard/Cargo.toml
cargo clippy --locked --manifest-path services/dashboard/Cargo.toml --all-targets -- -D warnings
python -B tests/integration/dashboard_smoke.py \
  --jpeg /path/to/800x600-wolf.jpg --chromium /path/to/chrome
```

The browser test uses Playwright and an installed Chromium-compatible browser. The demo uses a padded 800 × 600 copy of the known Wolf-positive fixture, the real V3 image and mock Telegram and speaker workers. It configures one qualifying frame for confirmation so emulated inference can populate the gallery despite skipped slots. Deployment configuration retains the three-frame default. The script leaves the verified project running unless given `--teardown`. Its review directory contains the project-specific Compose command, URL, and desktop and mobile screenshots.

- [x] Run eleven Rust tests and Clippy. Coverage includes counter parsing, thermal conversion, history retention, snapshots and deltas, event-feed recovery, service state handling, byte-preserving photo retrieval and five concurrent gallery requests.
- [x] Run the four-service Linux ARM64 browser smoke test in Chrome. It verified five ordered photographs and stable image loads, byte-identical JPEG retrieval with no additional V3 predictions, event-feed and browser reconnection, camera health transitions, unavailable and empty states, and mock alerts running during dashboard downtime.
- [x] Capture desktop and mobile screenshots in `services/dashboard/target/review/` and leave the verified stack running at [127.0.0.1:8080](http://127.0.0.1:8080).
- [ ] Confirm CSI capture, host CPU and memory readings, CPU thermal sensor access, resource use, and real alert peripherals on the physical Pi.

Docker Desktop reported 31.6 MB of image content and 144 MB on disk for `where-wolf/dashboard:milestone-4`. Across three Docker stats readings over 13.1 seconds under ARM64 emulation, the dashboard used 0.18% mean CPU and a median working set of 15.43 MiB, ranging from 14.83 to 15.85 MiB. The sample represents one connected Chrome viewer in the mock-enabled demo. The four healthy containers from project `where-wolf-dashboard-d88a6442` were left running for manual inspection.

The first browser pass caught a favicon request returning 404. Subsequent mobile passes exposed a content security policy conflict in the test harness and a cold-load queue issue when the browser requested all five photos together. The final run verified both viewports after these fixes.

The [final deployment guide](final-deployment.md) covers the four-image release and the native camera device setup.
