# Where-Wolf · Offline ARM64 deployment

The final bundle contains the approved V3 Rust NCNN inference, Rust camera, Rust event manager, and Rust dashboard images. Compose uses local tags with `pull_policy: never` and starts them on a project network using their service names. The dashboard is the only service with a published port. All four services restart unless stopped and have image health checks.

The default is a hardware-free smoke configuration with mock camera input and labeled mock host metrics on `http://127.0.0.1:8080`. Both alert workers default to disabled. The native override enables CSI capture and host metrics after device discovery. Telegram and ALSA are independent opt-ins.

## Transfer from Windows

Run this in Git Bash from the repository root. The explicit list transfers the release files and excludes credentials and fixtures.

```bash
ssh where-wolf@192.168.50.2 'umask 077; mkdir -p "$HOME/where-wolf-final"'
(
  cd docker-images/final || exit
  scp where-wolf-final-arm64.tar SHA256SUMS image-manifest.json README.md compose.yaml .env.example \
    compose.pi.example.yaml compose.audio.yaml compose.telegram.yaml configure-pi-camera.sh \
    where-wolf@192.168.50.2:where-wolf-final/
)
ssh where-wolf@192.168.50.2
```

## Verify and load on the Pi

Use Raspberry Pi OS Trixie ARM64 with Docker Engine and the Compose plugin already installed. SSH in with a user authorized to run Docker, then run:

```bash
cd "$HOME/where-wolf-final"
uname -m
docker compose version
sha256sum -c SHA256SUMS && docker load --input where-wolf-final-arm64.tar
cp -n .env.example .env
docker compose config --images
```

For a first boot in mock mode, run `docker compose up -d`. From Windows, inspect a Pi deployment bound to loopback with `ssh -N -L 8080:127.0.0.1:8080 where-wolf@192.168.50.2` and open [Where-Wolf](http://127.0.0.1:8080). If local port 8080 is already in use, forward host port 18080 instead and open `http://127.0.0.1:18080`.

## Configure native CSI and host metrics

Power down the Pi before attaching the CSI ribbon. After boot, check camera enumeration and topology on the host. `rpicam-hello` comes from Raspberry Pi camera applications. `media-ctl` comes from `v4l-utils` and is useful for device discovery. Install any missing diagnostic utilities before taking the host offline. [Raspberry Pi camera software](https://www.raspberrypi.com/documentation/accessories/camera-software.html)

```bash
cd "$HOME/where-wolf-final"
rpicam-hello --list-cameras
for node in /dev/media*; do
  [[ -c "$node" ]] && media-ctl -p -d "$node"
done
ls -l /dev/media* /dev/video* /dev/v4l-subdev* /dev/dma_heap/* 2>/dev/null || true
for sensor in /sys/class/thermal/thermal_zone*/type; do
  printf '%s: ' "$sensor"
  cat "$sensor"
done
```

Select the media, video, subdevice and DMA heap nodes the CSI sensor and the Pi 4 ISP actually need. For additional diagnostics with `strace` installed, a one-frame host capture can identify the nodes opened by libcamera. Run the capture during initial setup while the camera is free. The trace can include probes for unrelated devices, so cross-check it against the camera and ISP topology.

```bash
strace -f -e trace=open,openat,openat2 -o /tmp/where-wolf-camera-open.log \
  rpicam-vid --nopreview --frames 1 --width 800 --height 600 --codec mjpeg --output /dev/null
awk -F '"' '$2 ~ /^\/dev\/(media|video|v4l-subdev|dma_heap\/|dri\/renderD)/ && /= [0-9]+$/ { print $2 }' \
  /tmp/where-wolf-camera-open.log | sort -u
read -r -p 'Selected camera device paths, separated by spaces: ' -a camera_nodes
bash configure-pi-camera.sh "${camera_nodes[@]}"
sed -i '/^COMPOSE_FILE=/ { /:compose\.pi\.example\.yaml/! s/$/:compose.pi.example.yaml:compose.camera-devices.yaml/; }' .env
sed -i 's|^DASHBOARD_HOST_BIND=.*|DASHBOARD_HOST_BIND=192.168.50.2|' .env
docker compose config --quiet
```

The generated override grants only the selected character devices and the supplementary groups required by their permissions. Camera UID 10002 runs without privileged mode. If an inaccessible node is owned by root, configure a persistent udev rule for the specific node to assign a dedicated group with mode `0660`, reload the rules, and regenerate the override. The dashboard uses read-only mounts for host `/proc/stat` and `/proc/meminfo`. Verify that `thermal_zone0` represents the CPU. Set `DASHBOARD_THERMAL_PATH` in `.env` if the CPU uses another thermal zone visible in the container. If the sensor is invisible, add a read-only bind of the verified temperature file in a local override and set the in-container path.

The Pi's interface address must already be configured as `192.168.50.2`. Binding that address publishes the unauthenticated dashboard to the deployment LAN. Keep it on your trusted network or use the loopback binding and SSH forwarding.

## Enable Telegram on the Pi

The event manager accepts `TELEGRAM_MODE=enabled` and either `TELEGRAM_BOT_TOKEN` plus `TELEGRAM_CHAT_ID` or their `TELEGRAM_BOT_TOKEN_FILE` and `TELEGRAM_CHAT_ID_FILE` equivalents. This bundle uses file mounts. Open the bot chat and send `/start` before testing a private chat. A group must permit the bot to post photos. [Telegram sendPhoto](https://core.telegram.org/bots/api#sendphoto) · [Compose secrets](https://docs.docker.com/compose/how-tos/use-secrets)

Use hidden prompts in the SSH terminal. Continue with the ownership commands only after the two file writes succeed. The parent directory remains private, and group 10003 lets the event manager read the mounted files.

```bash
(
  set -e
  set +x
  umask 077
  mkdir -p secrets
  chmod 0700 secrets
  IFS= read -r -s -p 'Telegram bot token: ' token
  printf '\n' >&2
  IFS= read -r -s -p 'Telegram chat ID: ' chat
  printf '\n' >&2
  [[ -n $token && -n $chat ]]
  printf '%s\n' "$token" > secrets/telegram_bot_token
  printf '%s\n' "$chat" > secrets/telegram_chat_id
) && sudo chown "$(id -u):10003" secrets/telegram_bot_token secrets/telegram_chat_id && \
  chmod 0640 secrets/telegram_bot_token secrets/telegram_chat_id
```

After the preceding command succeeds, apply the overlay once:

```bash
sed -i '/^COMPOSE_FILE=/ { /:compose\.telegram\.yaml/! s/$/:compose.telegram.yaml/; }' .env
sed -i 's/^TELEGRAM_MODE=.*/TELEGRAM_MODE=enabled/' .env
docker compose config --quiet
```

Populate the credential files yourself on the deployment device. The shipped `.env.example` contains settings only. When rotating file contents by replacing the file inode, recreate the event manager during an authorized maintenance window so it mounts the new file.

## Optional ALSA setup

With the speaker connected, identify the ALSA card and playback device. `aplay` on the host is part of `alsa-utils`. Use your chosen prerecorded WAV file.

```bash
aplay -l
aplay -L
ls -l /dev/snd
read -r -p 'ALSA playback device (for example plughw:0,0): ' alsa_device
read -r -p 'ALSA control node (for example /dev/snd/controlC0): ' alsa_control
read -r -p 'ALSA playback node (for example /dev/snd/pcmC0D0p): ' alsa_playback
read -r -p 'Path to the prerecorded WAV file: ' alert_wav
aplay -D "$alsa_device" "$alert_wav"
install -m 0644 -- "$alert_wav" ./alert.wav
stat -Lc '%n group=%g mode=%a' -- "$alsa_control" "$alsa_playback"
```

After confirming both devices use the same accessible host audio group, apply the optional overlay once. ALSA checks and device parameters are unnecessary while `SPEAKER_MODE=disabled`.

```bash
sed -i '/^COMPOSE_FILE=/ { /:compose\.audio\.yaml/! s/$/:compose.audio.yaml/; }' .env
sed -i 's/^SPEAKER_MODE=.*/SPEAKER_MODE=enabled/; /^SPEAKER_ALSA_DEVICE=/d' .env
printf '\nSPEAKER_HOST_WAV=./alert.wav\nSPEAKER_ALSA_DEVICE=%s\nALSA_CONTROL_NODE=%s\nALSA_PLAYBACK_NODE=%s\nALSA_AUDIO_GID=%s\n' \
  "$alsa_device" "$alsa_control" "$alsa_playback" "$(stat -Lc '%g' -- "$alsa_playback")" >> .env
docker compose config --quiet
```

## Start, verify and stop

After initial configuration the entire stack starts with:

```bash
docker compose up -d
```

For the configuration bound to the Pi's interface, open [Where-Wolf on the Pi](http://192.168.50.2:8080). During startup V3 may need time to load the model and the camera may still be warming up.

```bash
docker compose ps
curl -fsS http://192.168.50.2:8080/health
docker compose exec -T camera where-wolf-camera healthcheck
docker compose exec -T event-manager where-wolf-event-manager healthcheck
docker compose logs --tail=80 inference camera event-manager dashboard
docker compose logs -f --tail=40 camera event-manager
```

Exit the log follower with Ctrl+C. A mock deployment bound to loopback uses `http://127.0.0.1:8080/health` instead. The V3 container's own Docker health status appears in `docker compose ps`. For a planned graceful shutdown of this deployment:

```bash
docker compose stop
```

## Troubleshooting

- **Existing deployment or port conflict.** The bundle uses the Compose project `where-wolf-final` with its own network and gallery volume. Check `docker compose ls`, `docker ps --filter publish=8080` and `sudo ss -ltnp 'sport = :8080'`. A prior service on loopback can coexist with a dashboard bound to a separate Pi interface address. A service bound on all interfaces can occupy both addresses. Arrange an authorized maintenance window before stopping a prior deployment. The standard bring-up commands target this project's containers.
- **Camera never becomes healthy.** Check host enumeration, CSI ribbon connection, the generated device list, ownership/group access and camera logs. If a previous camera container still holds the device, coordinate its shutdown before starting native capture.
- **Host metrics are unavailable.** Check that the Pi override is present in `COMPOSE_FILE`, the two `/proc` file mounts exist, and the thermal zone is readable. Labeled mock metrics indicate the mock configuration is active.
- **Telegram never reports photo sent.** Confirm enabled mode, credential files readable by container UID/GID 10003, the chat permission, and outbound HTTPS to Telegram. `text_sent` indicates the text fallback ran. Use service status and generic logs for diagnosis.
- **ALSA reports failure.** Confirm host playback, the selected control and playback nodes, their group access, and the in-container `/audio/alert.wav` mount. Keep the optional overlay out of `COMPOSE_FILE` when audio hardware is absent.
- **Docker requests an image.** Verify the exact four tags with `docker compose config --images` and `docker image ls`. Recheck the archive checksum and load the TAR if a tag is absent. The supplied Compose file has no image build sections.
- **Preserve the gallery.** The newest five available confirmed JPEGs live in the event manager's named volume. Use `docker compose stop` and retain the same Compose project name for subsequent starts.

## Outstanding native verification

The development stack was exercised under Docker Desktop ARM64 emulation. Native Pi validation covers CSI capture and minimum device/group mappings, host CPU and memory accuracy, CPU thermal access, dashboard reachability, offline image loading on the Pi, and actual ALSA playback with the chosen speaker and WAV. A live Telegram photo requires the user's credentials and an outbound network path. The default stack can run with networking to Telegram unavailable because alerts are disabled.
