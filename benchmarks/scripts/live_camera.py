import cv2
import threading
import time

from picamera2 import Picamera2

from http.server import (
    BaseHTTPRequestHandler,
    ThreadingHTTPServer
)


class LiveCamera:

    def __init__(self):

        self.camera = Picamera2()

        self.camera.configure(
            self.camera.create_video_configuration(
                main={
                    "size": (800, 600),
                    "format": "RGB888"
                }
            )
        )

        self.camera.start()

        self.condition = threading.Condition()

        self.latest_frame = None

        self.frame_id = 0

        self.closed = False

        self.server = None

        self.previous_time = None

        time.sleep(2)


    def capture(self):

        frame = self.camera.capture_array()

        success, encoded = cv2.imencode(
            ".jpg",
            frame,
            [cv2.IMWRITE_JPEG_QUALITY, 85]
        )

        if not success:
            raise RuntimeError("JPEG encoding failed")

        return frame, encoded.tobytes()


    def publish(self, frame, prediction):

        # Draw bounding boxes

        for detection in prediction["detections"]:

            box = detection["bounding_box"]

            x1 = int(box["x1"])
            y1 = int(box["y1"])
            x2 = int(box["x2"])
            y2 = int(box["y2"])

            label = (
                f'{detection["class_name"]} '
                f'{detection["confidence"]:.2f}'
            )

            cv2.rectangle(
                frame,
                (x1, y1),
                (x2, y2),
                (0, 255, 0),
                2
            )

            cv2.putText(
                frame,
                label,
                (x1, max(20, y1 - 8)),
                cv2.FONT_HERSHEY_SIMPLEX,
                0.6,
                (0, 255, 0),
                2
            )


        # Calculate observed detection FPS

        now = time.monotonic()

        fps = 0

        if self.previous_time is not None:

            fps = 1 / max(
                0.001,
                now - self.previous_time
            )

        self.previous_time = now


        # Add performance information

        lines = [
            f'Backend: {prediction["backend"]}',
            f'FPS: {fps:.2f}',
            f'Inference: {prediction["inference_time_ms"]:.2f} ms',
            f'Detections: {prediction["detection_count"]}'
        ]

        for i, line in enumerate(lines):

            cv2.putText(
                frame,
                line,
                (10, 25 + i * 25),
                cv2.FONT_HERSHEY_SIMPLEX,
                0.6,
                (0, 255, 255),
                2
            )


        # Encode annotated frame

        success, encoded = cv2.imencode(
            ".jpg",
            frame,
            [cv2.IMWRITE_JPEG_QUALITY, 85]
        )

        if success:

            with self.condition:

                self.latest_frame = encoded.tobytes()

                self.frame_id += 1

                self.condition.notify_all()


    def start_stream(self):

        camera = self

        class Handler(BaseHTTPRequestHandler):

            def log_message(self, *args):
                pass


            def do_GET(self):

                if self.path not in ("/", "/stream"):

                    self.send_error(404)

                    return


                self.connection.settimeout(3)

                self.send_response(200)

                self.send_header(
                    "Content-Type",
                    "multipart/x-mixed-replace; boundary=frame"
                )

                self.send_header(
                    "Cache-Control",
                    "no-store"
                )

                self.end_headers()

                last_id = -1

                try:

                    while True:

                        with camera.condition:

                            camera.condition.wait_for(
                                lambda:
                                camera.closed or
                                (
                                    camera.latest_frame is not None
                                    and camera.frame_id != last_id
                                )
                            )

                            if camera.closed:
                                break

                            frame = camera.latest_frame

                            last_id = camera.frame_id


                        self.wfile.write(
                            b"--frame\r\n"
                            b"Content-Type: image/jpeg\r\n"
                            + f"Content-Length: {len(frame)}\r\n\r\n".encode()
                            + frame
                            + b"\r\n"
                        )

                        self.wfile.flush()

                except OSError:

                    pass


        self.server = ThreadingHTTPServer(
            ("127.0.0.1", 8002),
            Handler
        )

        self.server.daemon_threads = True

        threading.Thread(
            target=self.server.serve_forever,
            daemon=True
        ).start()

        print("Camera stream available on port 8002")


    def close(self):

        with self.condition:

            self.closed = True

            self.condition.notify_all()

        if self.server is not None:

            self.server.shutdown()

            self.server.server_close()

        self.camera.stop()

        self.camera.close()
