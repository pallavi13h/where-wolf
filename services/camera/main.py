import argparse
import logging
import math
import os
import signal
import threading

import cv2

from live_camera import LiveCamera, MockCamera, PiCamera
from service import CameraHTTPServer, CameraStatus, InferenceClient, run_camera


def main():
    parser = argparse.ArgumentParser(description="Where-Wolf camera service")
    parser.add_argument("--mode", choices=("pi", "mock"), default=os.getenv("CAMERA_MODE", "pi"))
    parser.add_argument("--host", default=os.getenv("CAMERA_HOST", "0.0.0.0"))
    parser.add_argument("--port", type=int, default=os.getenv("CAMERA_PORT", "8002"))
    parser.add_argument("--inference-url", default=os.getenv(
        "INFERENCE_URL", "http://inference:8001/predict"
    ))
    parser.add_argument("--inference-timeout", type=float, default=os.getenv(
        "INFERENCE_TIMEOUT_SECONDS", "3"
    ))
    args = parser.parse_args()
    if args.mode not in ("pi", "mock"):
        parser.error("CAMERA_MODE must be pi or mock")
    if not 1 <= args.port <= 65535:
        parser.error("port must be between 1 and 65535")
    if not math.isfinite(args.inference_timeout) or args.inference_timeout <= 0:
        parser.error("inference timeout must be a positive finite number")

    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    cv2.setNumThreads(1)
    stop = threading.Event()
    for sig in (signal.SIGINT, signal.SIGTERM):
        signal.signal(sig, lambda *_: stop.set())
    source = MockCamera() if args.mode == "mock" else PiCamera()
    camera = LiveCamera(source)
    status = CameraStatus(args.mode, stale_after=args.inference_timeout + 2)
    inference = InferenceClient(args.inference_url, args.inference_timeout)
    try:
        with CameraHTTPServer((args.host, args.port), camera, status) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            logging.info("Camera listening on %s:%s (%s mode)", args.host, args.port, args.mode)
            try:
                run_camera(camera, inference, status, stop)
            finally:
                server.shutdown()
                thread.join()
    finally:
        camera.close()


if __name__ == "__main__":
    main()
