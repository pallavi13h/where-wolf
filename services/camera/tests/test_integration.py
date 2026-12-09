import json
import os
import threading
import time
import unittest
from contextlib import contextmanager
from email import policy
from email.parser import BytesParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.error import HTTPError
from urllib.request import urlopen

import cv2
import numpy as np

from camera_fixture import prediction
from live_camera import LiveCamera, MockCamera
from service import CameraHTTPServer, CameraStatus, InferenceClient, run_camera


@contextmanager
def running_server(server):
    with server:
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}"
        finally:
            server.shutdown()
            thread.join()


class InferenceFixture(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        message = BytesParser(policy=policy.default).parsebytes(
            f'Content-Type: {self.headers["Content-Type"]}\r\n\r\n'.encode() + body
        )
        parts = list(message.iter_parts())
        if self.path != "/predict" or len(parts) != 1:
            self.send_error(422)
            return
        part = parts[0]
        frame = cv2.imdecode(np.frombuffer(part.get_payload(decode=True), dtype=np.uint8),
                             cv2.IMREAD_COLOR)
        if (
            part.get_param("name", header="Content-Disposition") != "file"
            or part.get_filename() != "frame.jpg"
            or part.get_content_type() != "image/jpeg"
            or frame is None or frame.shape != (600, 800, 3)
        ):
            self.send_error(422)
            return
        self.server.calls.append(time.monotonic())
        if self.server.fail_first and len(self.server.calls) == 1:
            self.send_error(503)
            return
        body = json.dumps(prediction()).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


@contextmanager
def running_camera(predict_url, server_type=CameraHTTPServer, timeout=3):
    camera = LiveCamera(MockCamera())
    status = CameraStatus("mock", stale_after=timeout + 2)
    stop = threading.Event()
    server = server_type(("127.0.0.1", 0), camera, status)
    client = InferenceClient(predict_url, timeout)
    worker = threading.Thread(target=run_camera, args=(camera, client, status, stop))
    with running_server(server) as base_url:
        worker.start()
        try:
            yield base_url, status
        finally:
            stop.set()
            worker.join()
            camera.close()


def read_mjpeg(test, stream):
    test.assertEqual(stream.headers.get("Content-Type"),
                     "multipart/x-mixed-replace; boundary=frame")
    test.assertEqual(stream.readline(), b"--frame\r\n")
    test.assertEqual(stream.readline(), b"Content-Type: image/jpeg\r\n")
    header = stream.readline()
    test.assertTrue(header.startswith(b"Content-Length: "))
    length = int(header.split(b":", 1)[1])
    test.assertEqual(stream.readline(), b"\r\n")
    payload = stream.read(length)
    test.assertEqual(stream.read(2), b"\r\n")
    frame = cv2.imdecode(np.frombuffer(payload, dtype=np.uint8), cv2.IMREAD_COLOR)
    test.assertIsNotNone(frame)
    test.assertEqual(frame.shape, (600, 800, 3))
    return frame


def healthy_snapshot(test, status, successful_frames=1):
    deadline = time.monotonic() + 2
    while True:
        snapshot = status.snapshot()
        if snapshot["status"] == "healthy" and snapshot["successful_frames"] >= successful_frames:
            return snapshot
        if time.monotonic() >= deadline:
            test.fail(f"Camera did not report completed frames: {snapshot}")
        time.sleep(0.01)


class IntegrationTests(unittest.TestCase):
    def test_multipart_cadence_mjpeg_and_health(self):
        fixture = ThreadingHTTPServer(("127.0.0.1", 0), InferenceFixture)
        fixture.calls = []
        fixture.fail_first = False
        with running_server(fixture) as inference:
            with running_camera(inference + "/predict") as (camera, status):
                with urlopen(camera + "/", timeout=4) as stream:
                    first = read_mjpeg(self, stream)
                    second = read_mjpeg(self, stream)
                self.assertFalse(np.array_equal(first, second))
                with urlopen(camera + "/stream", timeout=4) as stream:
                    read_mjpeg(self, stream)
                healthy_snapshot(self, status)
                with urlopen(camera + "/health", timeout=4) as health:
                    result = json.load(health)
                    self.assertEqual(result["status"], "healthy")
                    self.assertEqual(result["mode"], "mock")
                    self.assertEqual(result["target_fps"], 2)
                    self.assertIsNotNone(result["last_capture_utc"])
                with self.assertRaises(HTTPError) as response:
                    urlopen(camera + "/unknown", timeout=4)
                with response.exception:
                    self.assertEqual(response.exception.code, 404)
        self.assertEqual(len(fixture.calls), status.snapshot()["successful_frames"])
        self.assertGreaterEqual(len(fixture.calls), 2)
        self.assertAlmostEqual(fixture.calls[1] - fixture.calls[0], 0.5, delta=0.25)

    def test_inference_failure_recovers_and_stream_cap_leaves_health_available(self):
        class LimitedServer(CameraHTTPServer):
            max_streams = 1

        fixture = ThreadingHTTPServer(("127.0.0.1", 0), InferenceFixture)
        fixture.calls = []
        fixture.fail_first = True
        with running_server(fixture) as inference:
            with self.assertLogs("service", "WARNING") as failure:
                with running_camera(inference + "/predict", LimitedServer) as (camera, status):
                    # The first response arrives before the first successful stream frame.
                    with urlopen(camera + "/stream", timeout=4) as stream:
                        read_mjpeg(self, stream)
                        snapshot = healthy_snapshot(self, status)
                        self.assertEqual(snapshot["failed_frames"], 1)
                        with self.assertRaises(HTTPError) as response:
                            urlopen(camera + "/", timeout=4)
                        with response.exception:
                            self.assertEqual(response.exception.code, 503)
                        with urlopen(camera + "/health", timeout=4) as health:
                            self.assertEqual(health.status, 200)
            self.assertIn("inference failed", failure.output[0])

    @unittest.skipUnless(os.getenv("WHERE_WOLF_LIVE_PREDICT_URL"), "requires a running V3 image")
    def test_mock_camera_with_real_v3(self):
        with running_camera(os.environ["WHERE_WOLF_LIVE_PREDICT_URL"], timeout=45) as (camera, status):
            with urlopen(camera + "/stream", timeout=50) as stream:
                read_mjpeg(self, stream)
                read_mjpeg(self, stream)
            healthy_snapshot(self, status, successful_frames=2)
