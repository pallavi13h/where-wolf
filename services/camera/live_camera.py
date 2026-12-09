"""Adapted from benchmarks/scripts/live_camera.py at commit 92ac938."""

import threading
import time

import cv2
import numpy as np


WIDTH, HEIGHT = 800, 600
JPEG_QUALITY = 85


def encode_jpeg(frame):
    success, encoded = cv2.imencode(
        ".jpg", frame, [cv2.IMWRITE_JPEG_QUALITY, JPEG_QUALITY]
    )
    if not success:
        raise RuntimeError("JPEG encoding failed")
    return encoded.tobytes()


class PiCamera:
    def __init__(self):
        from picamera2 import Picamera2

        self.camera = Picamera2()
        try:
            self.camera.configure(
                self.camera.create_video_configuration(
                    main={"size": (WIDTH, HEIGHT), "format": "RGB888"}
                )
            )
            self.camera.start()
            time.sleep(2)
        except Exception:
            self.camera.close()
            raise

    def capture_array(self):
        return self.camera.capture_array()

    def close(self):
        try:
            self.camera.stop()
        finally:
            self.camera.close()


class MockCamera:
    def __init__(self):
        self.frame_id = 0

    def capture_array(self):
        frame = np.full((HEIGHT, WIDTH, 3), (36, 48, 36), dtype=np.uint8)
        x = 80 + self.frame_id * 12 % 550
        cv2.rectangle(frame, (x, 240), (x + 100, 370), (70, 125, 185), -1)
        cv2.putText(frame, "Mock camera", (20, 570),
                    cv2.FONT_HERSHEY_SIMPLEX, 0.8, (230, 230, 230), 2)
        self.frame_id += 1
        return frame

    def close(self):
        pass


class LiveCamera:
    def __init__(self, source):
        self.source = source
        self.condition = threading.Condition()
        self.latest_frame = None
        self.frame_id = 0
        self.closed = False
        self.previous_time = None

    def capture(self):
        frame = self.source.capture_array()
        return frame, encode_jpeg(frame)

    def publish(self, frame, prediction):
        for detection in prediction["detections"]:
            box = detection["bounding_box"]
            x1, y1, x2, y2 = (int(box[key]) for key in ("x1", "y1", "x2", "y2"))
            label = f'{detection["class_name"]} {detection["confidence"]:.2f}'
            cv2.rectangle(frame, (x1, y1), (x2, y2), (0, 255, 0), 2)
            cv2.putText(frame, label, (x1, max(20, y1 - 8)),
                        cv2.FONT_HERSHEY_SIMPLEX, 0.6, (0, 255, 0), 2)

        now = time.monotonic()
        fps = 0 if self.previous_time is None else 1 / max(0.001, now - self.previous_time)
        self.previous_time = now
        lines = [
            f'Backend: {prediction["backend"]}',
            f"FPS: {fps:.2f}",
            f'Inference: {prediction["inference_time_ms"]:.2f} ms',
            f'Detections: {prediction["detection_count"]}',
        ]
        for index, line in enumerate(lines):
            cv2.putText(frame, line, (10, 25 + index * 25),
                        cv2.FONT_HERSHEY_SIMPLEX, 0.6, (0, 255, 255), 2)

        jpeg = encode_jpeg(frame)
        with self.condition:
            self.latest_frame = jpeg
            self.frame_id += 1
            self.condition.notify_all()

    def close(self):
        with self.condition:
            self.closed = True
            self.condition.notify_all()
        self.source.close()
