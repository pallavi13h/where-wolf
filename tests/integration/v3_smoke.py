"""Smoke test the existing V3 image over HTTP using only the standard library."""

import argparse
import json
import math
import os
import re
import struct
import subprocess
import sys
import time
import unittest
import uuid
import zlib
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


ROOT = Path(__file__).resolve().parents[2]
IMAGE = "where-wolf/detection:0.7.0-wolf-v3-rust-ncnn"
ARCHIVE_IMAGE_IDS = {
    "sha256:d04a9905d9f469e3fc7ac2b0120e30a87a93df831c59a496ae798c58399ed4c2",
    "sha256:457650ac51eb47143036795e183ee569b8ab507557ace0eefafd1a0470774c85",
}
CLASS_NAMES = ("Wolf", "Dog", "Fox")
TIMEOUT = 60


def blank_png():
    def chunk(name, data):
        return (struct.pack(">I", len(data)) + name + data
                + struct.pack(">I", zlib.crc32(name + data)))

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 800, 600, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(bytes((1 + 800 * 3) * 600)))
        + chunk(b"IEND", b"")
    )


class V3Smoke(unittest.TestCase):
    base_url = ""
    image = blank_png()
    image_type = "image/png"
    expect_wolf = False

    def request(self, path, data=None, headers=None):
        request = Request(self.base_url + path, data=data, headers=headers or {})
        try:
            response = urlopen(request, timeout=TIMEOUT)
        except HTTPError as error:
            response = error
        with response:
            self.assertEqual(response.headers.get_content_type(), "application/json")
            self.assertRegex(response.headers.get("X-Process-Time-Ms", ""), r"^\d+\.\d{2}$")
            return response.status, json.load(response)

    def upload(self, image, content_type, field="file"):
        boundary = uuid.uuid4().hex
        head = (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="{field}"; filename="smoke"\r\n'
            f"Content-Type: {content_type}\r\n\r\n"
        ).encode()
        return self.request(
            "/predict", head + image + f"\r\n--{boundary}--\r\n".encode(),
            {"Content-Type": f"multipart/form-data; boundary={boundary}"},
        )

    def test_root_and_health(self):
        self.assertEqual(self.request("/"), (200, {
            "service": "where-wolf-detection", "version": "0.7.0",
            "model": "YOLO26n", "backend": "rust-ncnn", "status": "running",
        }))
        status, health = self.request("/health")
        self.assertEqual(status, 200)
        self.assertGreaterEqual(health.pop("uptime_seconds"), 0)
        self.assertEqual(health, {
            "service": "where-wolf-detection", "status": "healthy",
            "model_loaded": True, "backend": "rust-ncnn",
        })

    def test_model_info(self):
        self.assertEqual(self.request("/model/info"), (200, {
            "model": "YOLO26n", "backend": "rust-ncnn", "version": "0.7.0",
            "image_size": 320, "confidence_threshold": 0.25, "iou_threshold": 0.45,
            "device": "cpu", "model_loaded": True,
        }))

    def test_prediction(self):
        status, pred = self.upload(self.image, self.image_type)
        self.assertEqual(status, 200)
        self.assertEqual(set(pred), {
            "model", "backend", "image_width", "image_height", "detection_count",
            "inference_time_ms", "total_latency_ms", "detections",
        })
        self.assertEqual((pred["model"], pred["backend"]), ("YOLO26n", "rust-ncnn"))
        for field in ("image_width", "image_height"):
            self.assertIs(type(pred[field]), int)
            self.assertGreater(pred[field], 0)
        self.assertIs(type(pred["detection_count"]), int)
        self.assertIsInstance(pred["detections"], list)
        self.assertEqual(pred["detection_count"], len(pred["detections"]))
        self.assertTrue(math.isfinite(pred["total_latency_ms"]))
        self.assertLessEqual(0, pred["inference_time_ms"])
        self.assertLessEqual(pred["inference_time_ms"], pred["total_latency_ms"])
        for detection in pred["detections"]:
            self.assertEqual(set(detection), {
                "class_id", "class_name", "confidence", "bounding_box",
            })
            class_id = detection["class_id"]
            self.assertIs(type(class_id), int)
            self.assertIn(class_id, range(len(CLASS_NAMES)))
            self.assertEqual(detection["class_name"], CLASS_NAMES[class_id])
            self.assertLessEqual(0.25, detection["confidence"])
            self.assertLessEqual(detection["confidence"], 1)
            box = detection["bounding_box"]
            self.assertEqual(set(box), {"x1", "y1", "x2", "y2"})
            self.assertTrue(0 <= box["x1"] <= box["x2"] <= pred["image_width"])
            self.assertTrue(0 <= box["y1"] <= box["y2"] <= pred["image_height"])
        if self.expect_wolf:
            self.assertTrue(any(d["class_id"] == 0 for d in pred["detections"]))

    def test_upload_errors(self):
        cases = (
            (b"bad JPEG", "image/jpeg", "file", 400),
            (b"", "image/jpeg", "file", 400),
            (b"text", "text/plain", "file", 415),
            (self.image, self.image_type, "wrong", 422),
            (b"x" * (10 * 1024 * 1024 + 1), "image/jpeg", "file", 413),
        )
        for image, mimetype, field, expected in cases:
            with self.subTest(status=expected, field=field):
                status, error = self.upload(image, mimetype, field)
                self.assertEqual(status, expected)
                self.assertEqual(set(error), {"detail"})
                self.assertIsInstance(error["detail"], str)

    def test_metrics(self):
        status, metrics = self.request("/metrics")
        self.assertEqual(status, 200)
        self.assertEqual(set(metrics), {
            "service", "backend", "uptime_seconds", "http_requests", "predictions",
            "total_detections", "average_inference_time_ms", "average_latency_ms",
        })
        self.assertEqual(metrics["service"], "where-wolf-detection")
        self.assertEqual(metrics["backend"], "rust-ncnn")
        for name in ("http_requests", "predictions"):
            counters = metrics[name]
            self.assertEqual(set(counters), {"total", "successful", "failed"})
            for value in counters.values():
                self.assertIs(type(value), int)
                self.assertGreaterEqual(value, 0)
            self.assertGreaterEqual(counters["total"], counters["successful"] + counters["failed"])
        for name in ("uptime_seconds", "total_detections", "average_inference_time_ms",
                     "average_latency_ms"):
            self.assertTrue(math.isfinite(metrics[name]))
            self.assertGreaterEqual(metrics[name], 0)


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True, timeout=60).strip()


def wait_ready(base_url):
    deadline = time.monotonic() + 180
    while time.monotonic() < deadline:
        try:
            with urlopen(base_url + "/health", timeout=2) as response:
                return json.load(response)
        except (URLError, OSError):
            pass
        time.sleep(0.5)
    raise RuntimeError(f"Service at {base_url} did not become ready within 180 seconds")


def smoke_camera_image(inference_container, image):
    platform = docker("image", "inspect", "--format", "{{.Os}}/{{.Architecture}}", image)
    if platform != "linux/arm64":
        raise RuntimeError(f"Expected an ARM64 camera image, found {platform}")
    camera = docker(
        "run", "--detach", "--rm", "--pull=never", "--platform=linux/arm64",
        "--network", f"container:{inference_container}",
        "--env", "CAMERA_MODE=mock",
        "--env", "INFERENCE_URL=http://127.0.0.1:8001/predict",
        "--env", "INFERENCE_TIMEOUT_SECONDS=45", image,
    )
    try:
        docker("exec", camera, "python3", "-c", "from picamera2 import Picamera2")
        base_url = f"http://{docker('port', inference_container, '8002/tcp')}"
        health = wait_ready(base_url)
        if (health["mode"], health["width"], health["height"]) != ("mock", 800, 600):
            raise RuntimeError(f"Unexpected camera health response: {health}")
        for path in ("/", "/stream"):
            with urlopen(base_url + path, timeout=50) as stream:
                if stream.headers.get("Content-Type") != "multipart/x-mixed-replace; boundary=frame":
                    raise RuntimeError("Unexpected MJPEG content type")
                if stream.readline() != b"--frame\r\n" or stream.readline() != b"Content-Type: image/jpeg\r\n":
                    raise RuntimeError("Unexpected MJPEG frame headers")
                length = int(stream.readline().removeprefix(b"Content-Length: ").strip())
                if not 0 < length < 1024 * 1024 or stream.readline() != b"\r\n":
                    raise RuntimeError("Invalid MJPEG frame length or header terminator")
                jpeg = stream.read(length)
                if not jpeg.startswith(b"\xff\xd8") or not jpeg.endswith(b"\xff\xd9"):
                    raise RuntimeError("Camera stream did not contain a complete JPEG")
        print(f"ARM64 camera entry point, Picamera2 import, health and MJPEG passed ({image})")
        print("Camera-only Docker Desktop samples under ARM64 emulation (CPU and memory):")
        for _ in range(3):
            print(docker("stats", "--no-stream", "--format", "{{.CPUPerc}} {{.MemUsage}}", camera))
    finally:
        docker("stop", camera)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--docker", action="store_true", help="start a disposable V3 container")
    source.add_argument("--url", help="base URL of an already running V3 service")
    parser.add_argument("--image", type=Path, help="optional known sample image (JPEG, PNG or WebP)")
    parser.add_argument("--expect-wolf", action="store_true", help="require a Wolf in the sample")
    parser.add_argument("--camera", action="store_true", help="also run mock-camera integration")
    parser.add_argument("--camera-image", help="also smoke-test a local ARM64 camera image")
    args = parser.parse_args()
    if args.expect_wolf and not args.image:
        parser.error("--expect-wolf requires --image")
    if args.camera_image and not args.docker:
        parser.error("--camera-image requires --docker")
    if args.image:
        types = {".jpg": "image/jpeg", ".jpeg": "image/jpeg",
                 ".png": "image/png", ".webp": "image/webp"}
        V3Smoke.image_type = types.get(args.image.suffix.lower())
        if not V3Smoke.image_type:
            parser.error("--image must be JPEG, PNG or WebP")
        V3Smoke.image = args.image.read_bytes()
    V3Smoke.expect_wolf = args.expect_wolf

    container = None
    try:
        if args.docker:
            identity, platform = docker(
                "image", "inspect", "--format", "{{.Id}} {{.Os}}/{{.Architecture}}", IMAGE
            ).split()
            if identity not in ARCHIVE_IMAGE_IDS or platform != "linux/arm64":
                raise RuntimeError(f"V3 tag differs from the verified ARM64 archive: {identity} {platform}")
            print(f"Verified Docker image {IMAGE} {identity} {platform}", flush=True)
            extra_ports = ["--publish", "127.0.0.1::8002"] if args.camera_image else []
            container = docker(
                "run", "--detach", "--rm", "--pull=never", "--platform=linux/arm64",
                "--publish", "127.0.0.1::8001", *extra_ports, IMAGE,
            )
            mapping = docker("port", container, "8001/tcp")
            if not re.fullmatch(r"127\.0\.0\.1:\d+", mapping):
                raise RuntimeError(f"Unexpected smoke test port mapping: {mapping}")
            V3Smoke.base_url = f"http://{mapping}"
        else:
            V3Smoke.base_url = args.url.rstrip("/")
        wait_ready(V3Smoke.base_url)
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(V3Smoke)
        success = unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful()
        if args.camera and success:
            env = dict(os.environ, WHERE_WOLF_LIVE_PREDICT_URL=V3Smoke.base_url + "/predict")
            result = subprocess.run(
                [sys.executable, "-B", "-m", "unittest", "discover", "-s", "tests",
                 "-p", "test_integration.py", "-v"],
                cwd=ROOT / "services" / "camera", env=env, timeout=150,
            )
            success = result.returncode == 0
        if args.camera_image and success:
            smoke_camera_image(container, args.camera_image)
        return 0 if success else 1
    finally:
        if container:
            docker("stop", container)


if __name__ == "__main__":
    raise SystemExit(main())
