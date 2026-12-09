"""Exercise the three ARM64 services in Compose with a known 800 x 600 Wolf JPEG."""

import argparse
import json
import os
import statistics
import tempfile
import time
import uuid
from pathlib import Path
from urllib.error import URLError
from urllib.request import urlopen

from camera_rust_smoke import cgroups, get
from v3_smoke import ARCHIVE_IMAGE_IDS, IMAGE, ROOT, docker


def poll(read, predicate, description, seconds=150):
    deadline = time.monotonic() + seconds
    last = None
    while time.monotonic() < deadline:
        try:
            last = read()
            if predicate(last):
                return last
        except (URLError, OSError):
            pass
        time.sleep(0.35)
    raise AssertionError(f"{description} timed out, latest response {last}")


def sample(container, event_url, seconds=15):
    start = time.monotonic()
    before_cpu, _ = cgroups(container)
    before_frames = get(event_url + "/health")["counters"]["successful"]
    memory = []
    for index in range(1, 4):
        time.sleep(max(0, start + seconds * index / 3 - time.monotonic()))
        after_cpu, working_set = cgroups(container)
        memory.append(working_set)
    elapsed = time.monotonic() - start
    after_frames = get(event_url + "/health")["counters"]["successful"]
    cpu = (after_cpu - before_cpu) / (elapsed * 10_000)
    print(f"Event manager (Docker Desktop ARM64 emulation): {elapsed:.1f} s, "
          f"{cpu:.2f}% mean CPU, working set {statistics.median(memory):.2f} MiB median "
          f"({min(memory):.2f} to {max(memory):.2f} MiB), "
          f"{after_frames - before_frames} successful camera frames received", flush=True)


def stack(compose, fixture):
    docker(*compose, "up", "-d", "--no-build")
    camera_id = docker(*compose, "ps", "-q", "camera")
    manager_id = docker(*compose, "ps", "-q", "event-manager")
    camera = "http://" + docker(*compose, "port", "camera", "8002")
    event = "http://" + docker(*compose, "port", "event-manager", "8003")
    inference = "http://" + docker(*compose, "port", "inference", "8001")
    poll(lambda: get(inference + "/health"), lambda health: health["model_loaded"], "V3 readiness")
    poll(lambda: get(camera + "/health"), lambda health: health["mode"] == "mock", "Rust camera readiness")
    rows = poll(lambda: get(event + "/photos"), lambda rows: rows and all(
        rows[0][name] == "mocked" for name in ("telegram", "speaker")), "stored photo and mock notifications")
    confirmed = rows[0]
    assert confirmed["detection"]["class_name"] == "Wolf"
    assert confirmed["detection"]["confidence"] >= 0.6
    assert confirmed["session_id"] == get(camera + "/health")["session_id"]
    with urlopen(f"{event}/photos/{confirmed['id']}", timeout=5) as response:
        assert response.headers.get_content_type() == "image/jpeg"
        assert response.read() == fixture.read_bytes()
    docker("exec", manager_id, "where-wolf-event-manager", "healthcheck")
    docker("exec", manager_id, "aplay", "--version")
    stats = get(event + "/stats")
    assert stats["confirmed_events"] >= 1 and stats["positive_frames"] >= 1
    print(f"V3 -> camera WebSocket -> confirmed Wolf ({confirmed['detection']['confidence']:.4f}) "
          "-> exact original JPEG and independent mock notifications passed", flush=True)
    sample(manager_id, event)

    before_restarts = get(camera + "/metrics")["event_publisher"]["connections"]
    docker(*compose, "restart", "-t", "5", "event-manager")
    event = "http://" + docker(*compose, "port", "event-manager", "8003")
    poll(lambda: get(camera + "/metrics"), lambda health:
         health["event_publisher"]["connections"] > before_restarts, "camera WebSocket reconnect")
    poll(lambda: get(event + "/health"), lambda health:
         health["camera_connections"] >= 1 and health["counters"]["successful"] >= 1, "post-restart ingestion")
    assert any(row["id"] == confirmed["id"] and row["telegram"] == "mocked"
               for row in get(event + "/photos"))
    with urlopen(f"{event}/photos/{confirmed['id']}", timeout=5) as response:
        assert response.read() == fixture.read_bytes()
    print("Camera publisher reconnected and the gallery volume survived event-manager restart", flush=True)

    docker(*compose, "stop", "-t", "5", "camera")
    assert docker("inspect", "--format", "{{.State.ExitCode}}", camera_id) == "0"
    before = get(inference + "/metrics")["predictions"]["total"]
    with urlopen(f"{event}/photos/{confirmed['id']}", timeout=5) as response:
        assert response.read() == fixture.read_bytes()
    assert get(inference + "/metrics")["predictions"]["total"] == before
    docker(*compose, "stop", "-t", "5", "event-manager")
    assert docker("inspect", "--format", "{{.State.ExitCode}}", manager_id) == "0"
    print("Gallery reads work with the camera stopped, V3 prediction count stayed flat, and both services stopped cleanly", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jpeg", type=Path, required=True, help="known Wolf-positive 800 x 600 JPEG")
    args = parser.parse_args()
    fixture = args.jpeg.resolve()
    if not fixture.is_file():
        parser.error("--jpeg must be an existing file")
    for image in (IMAGE, "where-wolf/camera-rust:milestone-3", "where-wolf/event-manager:milestone-3"):
        identity, platform = docker("image", "inspect", "--format", "{{.Id}} {{.Os}}/{{.Architecture}}", image).split()
        assert platform == "linux/arm64", (image, platform)
        if image == IMAGE:
            assert identity in ARCHIVE_IMAGE_IDS
        print(f"{image} {platform} {identity}", flush=True)

    os.environ.update(CAMERA_PUBLISHED_PORT="0", EVENT_PUBLISHED_PORT="0", CAMERA_MODE="mock",
                      INFERENCE_TIMEOUT_SECONDS="45", FRAME_MAX_AGE_SECONDS="45",
                      ALERT_MIN_CONFIDENCE="0.60", ALERT_CONSECUTIVE_FRAMES="1",
                      TELEGRAM_MODE="mock", SPEAKER_MODE="mock")
    with tempfile.TemporaryDirectory() as working:
        override = Path(working) / "smoke.json"
        override.write_text(json.dumps({"services": {
            "inference": {"ports": ["127.0.0.1:0:8001"]},
            "camera": {"environment": {"CAMERA_MOCK_JPEG": "/tmp/wolf.jpg"},
                       "volumes": [{"type": "bind", "source": str(fixture), "target": "/tmp/wolf.jpg",
                                    "read_only": True}]},
        }}), encoding="utf-8")
        compose = ("compose", "--project-name", "wolf-event-smoke-" + uuid.uuid4().hex[:8],
                   "-f", str(ROOT / "compose.yaml"), "-f", str(ROOT / "compose.local.yaml"),
                   "-f", str(override))
        try:
            stack(compose, fixture)
        finally:
            docker(*compose, "down", "-v", "-t", "5")


if __name__ == "__main__":
    main()
