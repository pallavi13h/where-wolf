import json
import logging
import math
import threading
import time
import uuid
from datetime import datetime, timezone
from http.client import HTTPException
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import cv2

from live_camera import HEIGHT, WIDTH


LOGGER = logging.getLogger(__name__)
FPS = 2
MAX_RESPONSE_BYTES = 2 * 1024 * 1024
CLASS_NAMES = ("Wolf", "Dog", "Fox")


def _number(value):
    if type(value) not in (int, float):
        return False
    try:
        return math.isfinite(value)
    except OverflowError:
        return False


def validate_prediction(data):
    if (
        not isinstance(data, dict)
        or data.get("model") != "YOLO26n"
        or data.get("backend") != "rust-ncnn"
        or type(data.get("image_width")) is not int
        or type(data.get("image_height")) is not int
        or data.get("image_width") != WIDTH
        or data.get("image_height") != HEIGHT
    ):
        raise ValueError("Unexpected inference model, backend or image dimensions")
    inference = data.get("inference_time_ms")
    total = data.get("total_latency_ms")
    detections = data.get("detections")
    count = data.get("detection_count")
    if (
        not _number(inference)
        or not _number(total)
        or not 0 <= inference <= total
        or not isinstance(detections, list)
        or type(count) is not int
        or count != len(detections)
    ):
        raise ValueError("Invalid inference timing or detection count")
    for detection in detections:
        if not isinstance(detection, dict):
            raise ValueError("Invalid detection")
        class_id = detection.get("class_id")
        confidence = detection.get("confidence")
        if (
            type(class_id) is not int
            or not 0 <= class_id < len(CLASS_NAMES)
            or detection.get("class_name") != CLASS_NAMES[class_id]
            or not _number(confidence)
            or not 0 <= confidence <= 1
        ):
            raise ValueError("Invalid detection class or confidence")
        box = detection.get("bounding_box")
        if not isinstance(box, dict):
            raise ValueError("Missing bounding box")
        coordinates = [box.get(key) for key in ("x1", "y1", "x2", "y2")]
        if not all(_number(value) for value in coordinates):
            raise ValueError("Invalid bounding box coordinates")
        x1, y1, x2, y2 = coordinates
        if not (0 <= x1 <= x2 <= WIDTH and 0 <= y1 <= y2 <= HEIGHT):
            raise ValueError("Bounding box outside the camera frame")
    return data


class InferenceClient:
    def __init__(self, url, timeout):
        self.url = url
        self.timeout = timeout

    def predict(self, jpeg):
        # Multipart upload adapted from benchmarks/scripts/benchmark.py at 92ac938.
        boundary = f"WhereWolf{uuid.uuid4().hex}"
        prefix = (
            f"--{boundary}\r\n"
            'Content-Disposition: form-data; name="file"; filename="frame.jpg"\r\n'
            "Content-Type: image/jpeg\r\n\r\n"
        ).encode("ascii")
        suffix = f"\r\n--{boundary}--\r\n".encode("ascii")
        request = Request(
            self.url, data=prefix + jpeg + suffix, method="POST",
            headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
        )
        try:
            with urlopen(request, timeout=self.timeout) as response:
                payload = response.read(MAX_RESPONSE_BYTES + 1)
        except HTTPError as error:
            error.close()
            raise
        if len(payload) > MAX_RESPONSE_BYTES:
            raise ValueError("Inference response exceeded the size limit")
        return validate_prediction(json.loads(payload))


class CameraStatus:
    def __init__(self, mode, stale_after):
        self.mode = mode
        self.stale_after = stale_after
        self.lock = threading.Lock()
        self.successful_frames = 0
        self.failed_frames = 0
        self.skipped_slots = 0
        self.last_slot = None
        self.last_success = None
        self.last_capture_utc = None
        self.failure = None

    def record(self, slot, skipped, captured_at, failure):
        with self.lock:
            previous_failure = self.failure
            self.failure = failure
            self.last_slot = slot
            self.skipped_slots += skipped
            if failure:
                self.failed_frames += 1
            else:
                self.successful_frames += 1
                self.last_success = time.monotonic()
                self.last_capture_utc = captured_at
        return previous_failure

    def snapshot(self):
        with self.lock:
            healthy = (
                self.failure is None
                and self.last_success is not None
                and time.monotonic() - self.last_success < self.stale_after
            )
            return {
                "status": "healthy" if healthy else "unavailable",
                "mode": self.mode,
                "width": WIDTH,
                "height": HEIGHT,
                "target_fps": FPS,
                "successful_frames": self.successful_frames,
                "failed_frames": self.failed_frames,
                "skipped_slots": self.skipped_slots,
                "last_slot": self.last_slot,
                "last_capture_utc": self.last_capture_utc,
                "failure": self.failure,
            }


def run_camera(camera, inference, status, stop, clock=time.monotonic):
    period = 1 / FPS
    start = clock()
    slot = 0
    while not stop.is_set():
        scheduled = start + slot * period
        if stop.wait(max(0, scheduled - clock())):
            break
        # Select the current slot directly after overruns. Never replay older slots.
        current_slot = max(slot, int((clock() - start) / period))
        captured_at = datetime.now(timezone.utc).isoformat()
        stage = "capture"
        failure = None
        try:
            frame, jpeg = camera.capture()
            stage = "inference"
            prediction = inference.predict(jpeg)
            stage = "stream encoding"
            camera.publish(frame, prediction)
        except (OSError, HTTPException, RuntimeError, ValueError, cv2.error) as error:
            failure = stage
            error_type = type(error).__name__
        previous_failure = status.record(current_slot, current_slot - slot, captured_at, failure)
        if failure != previous_failure:
            if failure:
                LOGGER.warning("Camera %s failed (%s)", failure, error_type)
            else:
                LOGGER.info("Camera pipeline recovered")
        slot = current_slot + 1


class CameraHTTPServer(ThreadingHTTPServer):
    # Reserve additional handler capacity for health checks while streams are open.
    max_streams = 8
    max_connections = 16

    def __init__(self, address, camera, status):
        self.camera = camera
        self.status = status
        self.streams = threading.BoundedSemaphore(self.max_streams)
        self.connections = threading.BoundedSemaphore(self.max_connections)
        super().__init__(address, CameraHandler)

    def process_request(self, request, client_address):
        if not self.connections.acquire(blocking=False):
            self.shutdown_request(request)
            return
        try:
            super().process_request(request, client_address)
        except Exception:
            self.connections.release()
            raise

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.connections.release()


class CameraHandler(BaseHTTPRequestHandler):
    def setup(self):
        self.request.settimeout(3)
        super().setup()

    def log_message(self, *_):
        pass

    def do_GET(self):
        if self.path == "/health":
            self.send_health()
        elif self.path in ("/", "/stream"):
            if not self.server.streams.acquire(blocking=False):
                self.send_error(503, "Camera stream capacity reached")
                return
            try:
                self.stream_frames()
            except OSError:
                pass
            finally:
                self.server.streams.release()
        else:
            self.send_error(404)

    def send_health(self):
        snapshot = self.server.status.snapshot()
        body = json.dumps(snapshot).encode()
        self.send_response(200 if snapshot["status"] == "healthy" else 503)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def stream_frames(self):
        self.send_response(200)
        self.send_header("Content-Type", "multipart/x-mixed-replace; boundary=frame")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        camera = self.server.camera
        last_id = 0
        idle_timeout = max(10, self.server.status.stale_after + 1)
        while True:
            with camera.condition:
                # Close idle clients when the camera stops publishing.
                if not camera.condition.wait_for(
                    lambda: camera.closed or camera.frame_id != last_id, timeout=idle_timeout
                ) or camera.closed:
                    return
                frame = camera.latest_frame
                last_id = camera.frame_id
            self.wfile.write(
                b"--frame\r\nContent-Type: image/jpeg\r\n"
                + f"Content-Length: {len(frame)}\r\n\r\n".encode()
                + frame + b"\r\n"
            )
            self.wfile.flush()
