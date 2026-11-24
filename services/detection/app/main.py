import time
import logging
from contextlib import asynccontextmanager
from threading import Lock

from fastapi import FastAPI, File, UploadFile, HTTPException, Request
from fastapi.responses import JSONResponse
from starlette.concurrency import run_in_threadpool

from .inference import inference_engine

from .config import (
    SERVICE_NAME,
    SERVICE_VERSION,
    MODEL_NAME,
    MODEL_BACKEND,
    IMAGE_SIZE,
    CONFIDENCE_THRESHOLD,
    IOU_THRESHOLD,
    DEVICE,
    HOST,
    PORT
)

logging.basicConfig(level=logging.INFO)
logger = logging.getLogger(__name__)

MAX_IMAGE_SIZE = 10 * 1024 * 1024

START_TIME = time.monotonic()

metrics_lock = Lock()

metrics = {
    "total_requests": 0,
    "successful_requests": 0,
    "failed_requests": 0,
    "prediction_requests": 0,
    "successful_predictions": 0,
    "failed_predictions": 0,
    "total_detections": 0,
    "total_inference_time_ms": 0.0,
    "total_latency_ms": 0.0
}


# Service lifecycle
@asynccontextmanager
async def lifespan(app: FastAPI):

    logger.info("Starting detection service")

    await run_in_threadpool(inference_engine.load_model)

    logger.info("Detection service is ready")

    yield

    logger.info("Shutting down detection service")


app = FastAPI(
    title="Where-Wolf Detection API",
    description="Lightweight YOLO11n NCNN object detection service",
    version=SERVICE_VERSION,
    lifespan=lifespan
)


# HTTP request monitoring
@app.middleware("http")
async def track_requests(request: Request, call_next):

    start_time = time.perf_counter()

    with metrics_lock:
        metrics["total_requests"] += 1

    try:
        response = await call_next(request)

    except Exception:
        with metrics_lock:
            metrics["failed_requests"] += 1

        raise

    with metrics_lock:
        if response.status_code < 400:
            metrics["successful_requests"] += 1
        else:
            metrics["failed_requests"] += 1

    request_time = (
        time.perf_counter() - start_time
    ) * 1000

    response.headers["X-Process-Time-Ms"] = str(
        round(request_time, 2)
    )

    return response


# Service information
@app.get("/")
def root():

    return {
        "service": SERVICE_NAME,
        "version": SERVICE_VERSION,
        "model": MODEL_NAME,
        "backend": MODEL_BACKEND,
        "status": (
            "running"
            if inference_engine.is_ready()
            else "not_ready"
        )
    }


# Health check
@app.get("/health")
def health():

    ready = inference_engine.is_ready()

    return JSONResponse(
        status_code=200 if ready else 503,
        content={
            "service": SERVICE_NAME,
            "status": "healthy" if ready else "unhealthy",
            "model_loaded": ready,
            "backend": MODEL_BACKEND,
            "uptime_seconds": round(
                time.monotonic() - START_TIME, 2
            )
        }
    )


# Model information
@app.get("/model/info")
def model_info():

    return {
        "model": MODEL_NAME,
        "backend": MODEL_BACKEND,
        "version": SERVICE_VERSION,
        "image_size": IMAGE_SIZE,
        "confidence_threshold": CONFIDENCE_THRESHOLD,
        "iou_threshold": IOU_THRESHOLD,
        "device": DEVICE,
        "model_loaded": inference_engine.is_ready()
    }


# Object detection
@app.post("/predict")
async def predict(file: UploadFile = File(...)):

    with metrics_lock:
        metrics["prediction_requests"] += 1

    try:
        if not inference_engine.is_ready():
            raise HTTPException(
                status_code=503,
                detail="Model is not ready"
            )

        if file.content_type not in (
            "image/jpeg",
            "image/png",
            "image/webp"
        ):
            raise HTTPException(
                status_code=415,
                detail="Unsupported image format"
            )

        image_bytes = await file.read(MAX_IMAGE_SIZE + 1)

        if len(image_bytes) > MAX_IMAGE_SIZE:
            raise HTTPException(
                status_code=413,
                detail="Image exceeds the 10 MB limit"
            )

        result = await run_in_threadpool(
            inference_engine.predict,
            image_bytes
        )

        with metrics_lock:
            metrics["successful_predictions"] += 1

            metrics["total_detections"] += (
                result["detection_count"]
            )

            metrics["total_inference_time_ms"] += (
                result["inference_time_ms"]
            )

            metrics["total_latency_ms"] += (
                result["total_latency_ms"]
            )

        return result

    except HTTPException:
        with metrics_lock:
            metrics["failed_predictions"] += 1

        raise

    except ValueError as error:
        with metrics_lock:
            metrics["failed_predictions"] += 1

        raise HTTPException(
            status_code=400,
            detail=str(error)
        ) from error

    except Exception as error:
        with metrics_lock:
            metrics["failed_predictions"] += 1

        logger.exception("Inference failed")

        raise HTTPException(
            status_code=500,
            detail="Object detection failed"
        ) from error

    finally:
        await file.close()


# Performance metrics
@app.get("/metrics")
def get_metrics():

    with metrics_lock:
        snapshot = metrics.copy()

    predictions = snapshot["successful_predictions"]

    average_inference = (
        snapshot["total_inference_time_ms"] / predictions
        if predictions > 0 else 0
    )

    average_latency = (
        snapshot["total_latency_ms"] / predictions
        if predictions > 0 else 0
    )

    return {
        "service": SERVICE_NAME,
        "backend": MODEL_BACKEND,
        "uptime_seconds": round(
            time.monotonic() - START_TIME, 2
        ),
        "http_requests": {
            "total": snapshot["total_requests"],
            "successful": snapshot["successful_requests"],
            "failed": snapshot["failed_requests"]
        },
        "predictions": {
            "total": snapshot["prediction_requests"],
            "successful": predictions,
            "failed": snapshot["failed_predictions"]
        },
        "total_detections": snapshot["total_detections"],
        "average_inference_time_ms": round(
            average_inference, 2
        ),
        "average_latency_ms": round(
            average_latency, 2
        )
    }


if __name__ == "__main__":

    import uvicorn

    uvicorn.run(
        app,
        host=HOST,
        port=PORT
    )