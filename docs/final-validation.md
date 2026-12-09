# Where-Wolf · Final release validation

The final bundle is in `docker-images/final/`. The archive is `where-wolf-final-arm64.tar`, 80,763,392 bytes. Its SHA-256 is `8dcd3ddbce487bfd52b386f560fbb92f35147c374b590db0c2dca2e8bf6d6695`. `image-manifest.json` records the full local image IDs, archive configuration digests and sizes. The bundle contains only the release images and the documented non-secret deployment files.

| Image | Local image ID prefix | Platform | Docker content | Docker disk usage |
|---|---|---|---:|---:|
| `where-wolf/detection:0.7.0-wolf-v3-rust-ncnn` | `d04a9905d9f4` | `linux/arm64` | 54.6 MB | 209 MB |
| `where-wolf/camera-rust:milestone-3` | `80f26a3fb62b` | `linux/arm64` | 48.2 MB | 221 MB |
| `where-wolf/event-manager:milestone-3` | `f6655dd20103` | `linux/arm64` | 37.0 MB | 161 MB |
| `where-wolf/dashboard:milestone-4` | `2eb195fb77d1` | `linux/arm64` | 31.6 MB | 144 MB |

Image footprints are the Docker Desktop figures. The TAR shares common layer blobs. Every exported layer hash and each archived ARM64 configuration digest matched the approved release. The V3 local index and archived configuration matched Milestone 1. The previous Milestone 3 archive still matched its unchanged SHA-256 sidecar.

## Telegram and deployment checks

- The compiled event manager started in enabled mode with the existing mounted credential files. The live test made one Telegram API attempt, recorded `photo_sent` for the confirmed Wolf event, and recorded the speaker mode as `disabled` with zero attempts. The isolated test project was removed without deleting its gallery volume. Default settings still disable both workers.
- The packaged Compose file started four healthy services from the local Docker store on a disposable internal network with container egress blocked. All four services used `pull_policy: never` and `restart: unless-stopped`. The base configuration publishes only dashboard port 8080. The runtime checks found no Python commands, sound-device mounts or Docker socket, and both camera and dashboard returned 404 for `/stream`.
- Both mock workers processed the fixture while the dashboard container was stopped. Five byte-identical photographs and their statuses survived event-manager container recreation on its named volume. Retrieving the five photos through the dashboard after stopping the camera left V3's prediction count unchanged.
- The camera device override helper generated a deduplicated device list from disposable Linux character devices and refused to overwrite an existing override. The documented Git Bash and Pi shell blocks were syntax-checked. An independent `sha256sum -c SHA256SUMS` passed for all shipped files.

The first offline smoke run timed out at camera readiness with the native three-second inference deadline under emulation. The successful rerun set a 45-second camera inference deadline inside the isolated test. The delivered native configuration retains the three-second default. The release was validated from the populated Docker Desktop image store, and the archive was inspected independently. Loading it into a clean native Pi image store remains outstanding.

## Runtime bounds

| Component | Bounds reviewed |
|---|---|
| Camera | 32 JPEGs, 8 MiB total, maximum age 90 seconds, and a 16-message event queue. |
| Event manager | Five persisted JPEGs, at most 1 MiB per photo, a temporary file during replacement, 64 recent events, 256 remembered frame slots, a five-minute statistics window, an eight-job photo queue and separate four-job alert queues. |
| Dashboard | 300 samples within five minutes, five gallery entries, bounded WebSocket broadcasting and concurrency, and eight admitted JPEG downloads with four upstream fetches at a time. |

## Commands used

```bash
python -B infrastructure/raspberry-pi/export-final.py
python -B tests/integration/final_deployment_smoke.py --jpeg services/dashboard/target/review/wolf-800x600.jpg
(cd docker-images/final && sha256sum -c SHA256SUMS)
```

The real Telegram run used `tests/integration/telegram_live_smoke.py --send` with the same fixture. Running that explicit send test again requests another notification. See the [local Telegram procedure](telegram-local.md) for credential-file setup and the [deployment guide](final-deployment.md) for Pi commands and remaining native validation.
