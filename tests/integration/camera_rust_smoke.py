"""Verify the Milestone 1B Compose stack against local ARM64 V3 and optionally compare cameras."""

import argparse
import json
import os
import statistics
import tempfile
import time
import uuid
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import urlopen

from v3_smoke import ARCHIVE_IMAGE_IDS, IMAGE, ROOT, docker, wait_ready


SERVICE = ROOT / "services" / "camera-rust"
FIXTURE = SERVICE / "fixtures" / "mock.jpg"
RUST = "where-wolf/camera-rust:milestone-1b"
PYTHON = "where-wolf/camera:milestone-1"
PYTHON_FIXTURE_ADAPTER = """
import cv2
import main

class FixtureCamera:
    def __init__(self):
        self.frame = cv2.imread('/tmp/mock.jpg')
        assert self.frame.shape == (600, 800, 3)

    def capture_array(self):
        return self.frame.copy()

    def close(self):
        pass

main.MockCamera = FixtureCamera
main.main()
"""


def get(url):
    with urlopen(url, timeout=5) as response:
        return json.load(response)


def identity(image):
    platform, image_id = docker(
        "image", "inspect", "--format", "{{.Os}}/{{.Architecture}} {{.Id}}", image,
    ).split()
    assert platform == "linux/arm64", (image, platform)
    print(f"{image} {platform} {image_id}", flush=True)
    return image_id


def verify_rust(base_url, fixture, expect_wolf):
    health = wait_ready(base_url)
    assert (health["mode"], health["width"], health["height"], health["target_fps"]) == (
        "mock", 800, 600, 2,
    ), health
    counts = health["prediction_requests"]
    assert counts["total"] >= counts["successful"] >= 1
    assert health["buffer_frames"] >= 1 and health["buffer_bytes"] > 0
    latest = get(base_url + "/latest")
    prediction = latest["prediction"]
    assert (prediction["model"], prediction["backend"]) == ("YOLO26n", "rust-ncnn")
    assert (prediction["image_width"], prediction["image_height"]) == (800, 600)
    if expect_wolf:
        wolves = [item["confidence"] for item in prediction["detections"]
                  if item["class_id"] == 0 and item["class_name"] == "Wolf"]
        assert wolves, prediction
        print(f"V3 Wolf confidence from camera fixture: {max(wolves):.4f}", flush=True)
    assert latest["captured_at_unix_ms"] > 0
    assert latest["session_id"] == health["session_id"]
    with urlopen(base_url + latest["frame_path"], timeout=5) as response:
        assert response.headers.get_content_type() == "image/jpeg"
        assert response.headers["Cache-Control"] == "no-store"
        assert response.read() == fixture.read_bytes()
    try:
        urlopen(base_url + "/stream", timeout=5).close()
    except HTTPError as error:
        with error:
            assert error.code == 404
    else:
        raise AssertionError("Unexpected continuous stream")
    print("Rust readiness, counters, V3 response, and byte-identical JPEG retrieval passed", flush=True)


def cgroups(container):
    output = docker("exec", container, "cat", "/sys/fs/cgroup/cpu.stat",
                    "/sys/fs/cgroup/memory.current", "/sys/fs/cgroup/memory.stat")
    current = None
    fields = {}
    for line in output.splitlines():
        parts = line.split()
        if len(parts) == 1:
            current = int(parts[0])
        elif parts[1].isdigit():
            fields[parts[0]] = int(parts[1])
    return fields["usage_usec"], (current - fields["inactive_file"]) / 2**20


def measure(label, container, base_url, seconds):
    before = wait_ready(base_url)
    start = time.monotonic()
    cpu_before, _ = cgroups(container)
    memory = []
    for sample in range(1, 6):
        deadline = start + seconds * sample / 5
        time.sleep(max(0, deadline - time.monotonic()))
        cpu_after, working_set = cgroups(container)
        memory.append(working_set)
    elapsed = time.monotonic() - start
    after = get(base_url + "/metrics") if label == "Rust" else wait_ready(base_url)
    counters = {field: after[field] - before[field] for field in (
        "successful_frames", "failed_frames", "skipped_slots",
    )}
    cpu_percent = (cpu_after - cpu_before) / (elapsed * 10_000)
    print(f"{label}: {elapsed:.1f} s, {cpu_percent:.2f}% mean CPU "
          f"(100% = one core), working set {statistics.median(memory):.2f} MiB median "
          f"({min(memory):.2f}–{max(memory):.2f} MiB, five samples), {counters}", flush=True)
    assert counters["successful_frames"] > 0 and counters["failed_frames"] == 0, counters


def run_smoke(args, fixture, override=None):
    assert identity(IMAGE) in ARCHIVE_IMAGE_IDS, "unexpected V3 image identity"
    identity(RUST)
    if args.compare_seconds:
        identity(PYTHON)
    project = f"camera-rust-smoke-{uuid.uuid4().hex[:8]}"
    compose = ("compose", "-f", str(SERVICE / "compose.yaml"))
    if override is not None:
        compose += ("-f", str(override))
    compose += ("--project-name", project)
    os.environ["CAMERA_PUBLISHED_PORT"] = "0"
    os.environ["INFERENCE_TIMEOUT_SECONDS"] = "45"
    try:
        docker(*compose, "up", "-d", "--no-build")
        rust = docker(*compose, "ps", "-q", "camera")
        base_url = f"http://{docker(*compose, 'port', 'camera', '8002')}"
        print(docker("exec", rust, "rpicam-vid", "--version"), flush=True)
        packages = docker("exec", rust, "dpkg-query", "-W", "-f", "${Package}\\n").splitlines()
        assert not any(name.startswith(("python", "libpython", "libopencv", "libgtk", "libqt"))
                       for name in packages), packages
        verify_rust(base_url, fixture, args.expect_wolf)
        docker("exec", rust, "where-wolf-camera", "healthcheck")
        if args.compare_seconds:
            measure("Rust", rust, base_url, args.compare_seconds)
        docker(*compose, "stop", "-t", "5", "camera")
        assert docker("inspect", "--format", "{{.State.ExitCode}}", rust) == "0"
        print("Rust camera shut down cleanly on SIGTERM", flush=True)

        if args.compare_seconds:
            python = docker(
                "run", "--detach", "--rm", "--pull=never", "--platform=linux/arm64",
                "--network", f"{project}_default", "--publish", "127.0.0.1::8002",
                "--env", "CAMERA_MODE=mock", "--env", "INFERENCE_TIMEOUT_SECONDS=45",
                "--mount", f"type=bind,source={fixture},target=/tmp/mock.jpg,readonly",
                "--entrypoint", "python3", PYTHON, "-c", PYTHON_FIXTURE_ADAPTER,
            )
            try:
                python_url = f"http://{docker('port', python, '8002/tcp')}"
                measure("Python", python, python_url, args.compare_seconds)
            finally:
                docker("stop", python)
    finally:
        docker(*compose, "down", "-t", "5")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compare-seconds", type=int, default=0,
                        help="also measure each camera for this long on Docker Desktop")
    parser.add_argument("--jpeg", type=Path, help="optional existing 800 x 600 JPEG")
    parser.add_argument("--expect-wolf", action="store_true", help="require a Wolf in the sample")
    args = parser.parse_args()
    if args.compare_seconds and args.compare_seconds < 20:
        parser.error("--compare-seconds must be at least 20 for ARM64 emulation")
    if args.expect_wolf and args.jpeg is None:
        parser.error("--expect-wolf requires --jpeg")
    if args.jpeg is None:
        run_smoke(args, FIXTURE)
        return
    fixture = args.jpeg.resolve()
    if not fixture.is_file():
        parser.error("--jpeg must be an existing file")
    with tempfile.TemporaryDirectory() as directory:
        override = Path(directory) / "fixture.json"
        override.write_text(json.dumps({"services": {"camera": {
            "environment": {"CAMERA_MOCK_JPEG": "/tmp/mock.jpg"},
            "volumes": [{"type": "bind", "source": str(fixture), "target": "/tmp/mock.jpg",
                         "read_only": True}],
        }}}), encoding="utf-8")
        run_smoke(args, fixture, override)


if __name__ == "__main__":
    main()
