import os
import json
import unittest
import uuid

from pathlib import Path
from urllib.request import Request, urlopen
from urllib.error import HTTPError


BASE_URL = os.getenv(
    "API_URL",
    "http://127.0.0.1:8001"
)

EXPECTED_BACKEND = os.getenv(
    "EXPECTED_BACKEND",
    "rust-ncnn"
)

EXPECTED_MODEL = os.getenv(
    "EXPECTED_MODEL",
    "YOLO11n"
)

EXPECTED_VERSION = os.getenv(
    "EXPECTED_VERSION",
    "0.3.0"
)

MAX_UPLOAD_SIZE = 10 * 1024 * 1024

TEST_IMAGE = (
    Path(__file__).resolve().parent.parent
    / "test.jpg"
)


# ========================================
# HTTP request helper
# ========================================

def send_request(request):

    try:

        with urlopen(request, timeout=60) as response:

            return (
                response.status,
                json.loads(response.read()),
                response.headers,
            )

    except HTTPError as error:

        body = error.read()

        try:
            body = json.loads(body)
        except (ValueError, UnicodeDecodeError):
            body = body.decode(
                "utf-8",
                errors="replace"
            )

        return (
            error.code,
            body,
            error.headers,
        )


# ========================================
# GET request helper
# ========================================

def get(endpoint):

    request = Request(
        BASE_URL + endpoint,
        method="GET"
    )

    return send_request(request)


# ========================================
# Multipart image upload helper
# ========================================

def upload(
    data,
    filename="test.jpg",
    content_type="image/jpeg",
    field_name="file",
):

    boundary = uuid.uuid4().hex

    prefix = (
        f"--{boundary}\r\n"
        f'Content-Disposition: form-data; '
        f'name="{field_name}"; '
        f'filename="{filename}"\r\n'
        f"Content-Type: {content_type}\r\n\r\n"
    ).encode()

    suffix = (
        f"\r\n--{boundary}--\r\n"
    ).encode()

    body = prefix + data + suffix

    request = Request(
        BASE_URL + "/predict",
        data=body,
        headers={
            "Content-Type":
                f"multipart/form-data; "
                f"boundary={boundary}"
        },
        method="POST",
    )

    return send_request(request)


# ========================================
# API test suite
# ========================================

class TestDetectionAPI(unittest.TestCase):

    # T01 - Root endpoint

    def test_01_root(self):

        status, body, headers = get("/")

        self.assertEqual(status, 200)

        self.assertEqual(
            body["service"],
            "where-wolf-detection"
        )

        self.assertEqual(
            body["backend"],
            EXPECTED_BACKEND
        )

        self.assertEqual(
            body["model"],
            EXPECTED_MODEL
        )

        self.assertEqual(
            body["version"],
            EXPECTED_VERSION
        )

        self.assertEqual(
            body["status"],
            "running"
        )

        self.assertIn(
            "X-Process-Time-Ms",
            headers
        )


    # T02 - Health endpoint

    def test_02_health(self):

        status, body, _ = get("/health")

        self.assertEqual(status, 200)

        self.assertEqual(
            body["status"],
            "healthy"
        )

        self.assertTrue(
            body["model_loaded"]
        )

        self.assertEqual(
            body["backend"],
            EXPECTED_BACKEND
        )

        self.assertGreaterEqual(
            body["uptime_seconds"],
            0
        )


    # T03 - Model information

    def test_03_model_info(self):

        status, body, _ = get("/model/info")

        self.assertEqual(status, 200)

        self.assertEqual(
            body["model"],
            EXPECTED_MODEL
        )

        self.assertEqual(
            body["backend"],
            EXPECTED_BACKEND
        )

        self.assertEqual(
            body["image_size"],
            320
        )

        self.assertAlmostEqual(
            body["confidence_threshold"],
            0.40,
            places=5
        )

        self.assertAlmostEqual(
            body["iou_threshold"],
            0.45,
            places=5
        )

        self.assertEqual(
            body["device"],
            "cpu"
        )

        self.assertTrue(
            body["model_loaded"]
        )


    # T04 - Valid image prediction

    def test_04_valid_prediction(self):

        image_bytes = TEST_IMAGE.read_bytes()

        status, body, _ = upload(image_bytes)

        self.assertEqual(status, 200)

        required_fields = {
            "model",
            "backend",
            "image_width",
            "image_height",
            "detection_count",
            "inference_time_ms",
            "total_latency_ms",
            "detections",
        }

        self.assertTrue(
            required_fields.issubset(body)
        )

        self.assertEqual(
            body["backend"],
            EXPECTED_BACKEND
        )

        self.assertEqual(
            body["detection_count"],
            len(body["detections"])
        )

        self.assertGreater(
            body["image_width"],
            0
        )

        self.assertGreater(
            body["image_height"],
            0
        )

        self.assertGreaterEqual(
            body["inference_time_ms"],
            0
        )

        self.assertGreaterEqual(
            body["total_latency_ms"],
            body["inference_time_ms"]
        )

        for detection in body["detections"]:

            self.assertIn(
                "class_id",
                detection
            )

            self.assertIn(
                "class_name",
                detection
            )

            self.assertGreaterEqual(
                detection["confidence"],
                0.40
            )

            self.assertLessEqual(
                detection["confidence"],
                1.0
            )

            bbox = detection["bounding_box"]

            self.assertLessEqual(
                0,
                bbox["x1"]
            )

            self.assertLessEqual(
                bbox["x1"],
                bbox["x2"]
            )

            self.assertLessEqual(
                bbox["x2"],
                body["image_width"]
            )

            self.assertLessEqual(
                0,
                bbox["y1"]
            )

            self.assertLessEqual(
                bbox["y1"],
                bbox["y2"]
            )

            self.assertLessEqual(
                bbox["y2"],
                body["image_height"]
            )


    # T05 - Corrupted image

    def test_05_corrupted_image(self):

        status, _, _ = upload(
            b"this is not a valid image"
        )

        self.assertEqual(status, 400)


    # T06 - Unsupported format

    def test_06_unsupported_format(self):

        status, _, _ = upload(
            b"plain text content",
            filename="test.txt",
            content_type="text/plain"
        )

        self.assertEqual(status, 415)


    # T07 - Missing file field

    def test_07_missing_file(self):

        status, _, _ = upload(
            b"test content",
            field_name="incorrect_field"
        )

        self.assertEqual(status, 422)


    # T08 - Oversized image

    def test_08_oversized_image(self):

        oversized_data = (
            b"x" * (MAX_UPLOAD_SIZE + 1)
        )

        status, _, _ = upload(
            oversized_data
        )

        self.assertEqual(status, 413)


    # T09 - Metrics endpoint

    def test_09_metrics(self):

        status, body, _ = get("/metrics")

        self.assertEqual(status, 200)

        required_fields = {
            "service",
            "backend",
            "uptime_seconds",
            "http_requests",
            "predictions",
            "total_detections",
            "average_inference_time_ms",
            "average_latency_ms",
        }

        self.assertTrue(
            required_fields.issubset(body)
        )

        self.assertEqual(
            body["backend"],
            EXPECTED_BACKEND
        )

        for counter in [
            "http_requests",
            "predictions"
        ]:

            self.assertIn(
                "total",
                body[counter]
            )

            self.assertIn(
                "successful",
                body[counter]
            )

            self.assertIn(
                "failed",
                body[counter]
            )

            self.assertGreaterEqual(
                body[counter]["total"],
                body[counter]["successful"]
                + body[counter]["failed"]
            )

        self.assertGreaterEqual(
            body["average_inference_time_ms"],
            0
        )

        self.assertGreaterEqual(
            body["average_latency_ms"],
            0
        )


if __name__ == "__main__":

    unittest.main(verbosity=2)