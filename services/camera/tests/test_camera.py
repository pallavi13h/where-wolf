import sys
import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

import cv2
import numpy as np

from camera_fixture import prediction
from live_camera import LiveCamera, MockCamera, PiCamera, encode_jpeg
from service import CameraStatus, run_camera, validate_prediction


class Clock:
    def __init__(self):
        self.now = 0.0
        self.stopped = False

    def __call__(self):
        return self.now

    def is_set(self):
        return self.stopped

    def wait(self, delay):
        self.now += delay
        return self.stopped


class CameraTests(unittest.TestCase):
    def test_picamera_configuration_and_cleanup(self):
        driver = Mock()
        module = SimpleNamespace(Picamera2=Mock(return_value=driver))
        with patch.dict(sys.modules, {"picamera2": module}), patch("live_camera.time.sleep") as sleep:
            camera = PiCamera()
            driver.create_video_configuration.assert_called_once_with(
                main={"size": (800, 600), "format": "RGB888"}
            )
            driver.configure.assert_called_once_with(driver.create_video_configuration.return_value)
            driver.start.assert_called_once_with()
            sleep.assert_called_once_with(2)
            self.assertIs(camera.capture_array(), driver.capture_array.return_value)
            camera.close()
            driver.stop.assert_called_once_with()
            driver.close.assert_called_once_with()

    def test_jpeg_and_detection_overlay(self):
        camera = LiveCamera(MockCamera())
        self.addCleanup(camera.close)
        raw, jpeg = camera.capture()
        decoded = cv2.imdecode(np.frombuffer(jpeg, dtype=np.uint8), cv2.IMREAD_COLOR)
        self.assertEqual(decoded.shape, (600, 800, 3))
        with patch("live_camera.cv2.imencode", wraps=cv2.imencode) as imencode:
            encode_jpeg(raw)
            extension, image, options = imencode.call_args.args
        self.assertEqual(extension, ".jpg")
        self.assertIs(image, raw)
        self.assertEqual(options, [cv2.IMWRITE_JPEG_QUALITY, 85])
        with patch("live_camera.cv2.putText", wraps=cv2.putText) as put_text:
            camera.publish(raw, prediction())
            self.assertEqual(
                [call.args[1] for call in put_text.call_args_list],
                ["Wolf 0.90", "Backend: rust-ncnn", "FPS: 0.00", "Inference: 10.10 ms", "Detections: 1"],
            )
        streamed = cv2.imdecode(np.frombuffer(camera.latest_frame, dtype=np.uint8), cv2.IMREAD_COLOR)
        self.assertEqual(streamed.shape, decoded.shape)
        blue, green, red = map(int, streamed[310, 420])
        self.assertGreater(green, max(blue, red) + 35)
        self.assertEqual(camera.frame_id, 1)

    def test_prediction_validation_accepts_empty_and_rejects_bad_data(self):
        empty = dict(prediction(), detections=[], detection_count=0)
        self.assertEqual(validate_prediction(empty), empty)
        for field, value in (
            ("image_width", 320), ("backend", "other"), ("detection_count", True),
            ("inference_time_ms", float("nan")), ("total_latency_ms", 10 ** 400),
        ):
            with self.subTest(field=field), self.assertRaises(ValueError):
                validate_prediction(dict(prediction(), **{field: value}))
        for field, value in (
            ("class_id", 9), ("class_name", "Dog"),
            ("bounding_box", {"x1": 5, "y1": 6, "x2": 3, "y2": 11}),
        ):
            bad = prediction()
            bad["detections"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                validate_prediction(bad)

    def test_monotonic_schedule_skips_missed_slots_without_replay(self):
        clock = Clock()
        calls = []

        def capture():
            calls.append(clock())
            return None, b"jpeg"

        def predict(_):
            if len(calls) == 1:
                clock.now += 1.2
            if len(calls) == 4:
                clock.stopped = True
            return prediction()

        camera = SimpleNamespace(capture=capture, publish=Mock())
        status = CameraStatus("mock", stale_after=5)
        run_camera(camera, SimpleNamespace(predict=predict), status, clock, clock)
        self.assertEqual(calls, [0.0, 1.2, 1.5, 2.0])
        self.assertEqual(camera.publish.call_count, 4)
        self.assertEqual(status.snapshot()["skipped_slots"], 1)
        self.assertEqual(status.snapshot()["last_slot"], 4)

    def test_health_expires_with_monotonic_time(self):
        with patch("service.time.monotonic", side_effect=[100, 102, 106]):
            status = CameraStatus("mock", stale_after=5)
            self.assertEqual(status.snapshot()["status"], "unavailable")
            status.record(0, 0, "2026-01-01T10:00:00+00:00", None)
            self.assertEqual(status.snapshot()["status"], "healthy")
            self.assertEqual(status.snapshot()["status"], "unavailable")
