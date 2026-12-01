import cv2
import numpy as np
import pytest

from fastapi.testclient import TestClient
from app.main import app


@pytest.fixture(scope="module")
def client():
    with TestClient(app) as test_client:
        yield test_client


def test_root(client):
    response = client.get("/")

    assert response.status_code == 200
    assert response.json()["backend"] == "native-ncnn"


def test_health(client):
    response = client.get("/health")

    assert response.status_code == 200
    assert response.json()["model_loaded"] is True
    assert response.json()["status"] == "healthy"


def test_model_info(client):
    response = client.get("/model/info")

    assert response.status_code == 200
    assert response.json()["model"] == "YOLO26n"
    assert response.json()["backend"] == "native-ncnn"
    assert response.json()["image_size"] == 320


def test_valid_prediction(client):
    image = np.zeros(
        (320, 320, 3),
        dtype=np.uint8
    )

    success, encoded_image = cv2.imencode(
        ".jpg", image
    )

    assert success

    response = client.post(
        "/predict",
        files={
            "file": (
                "test.jpg",
                encoded_image.tobytes(),
                "image/jpeg"
            )
        }
    )

    assert response.status_code == 200

    result = response.json()

    assert result["backend"] == "native-ncnn"
    assert result["image_width"] == 320
    assert result["image_height"] == 320
    assert isinstance(result["detections"], list)
    assert result["detection_count"] == len(
        result["detections"]
    )
    assert result["inference_time_ms"] >= 0


def test_invalid_image(client):
    response = client.post(
        "/predict",
        files={
            "file": (
                "invalid.jpg",
                b"invalid image content",
                "image/jpeg"
            )
        }
    )

    assert response.status_code == 400


def test_unsupported_file(client):
    response = client.post(
        "/predict",
        files={
            "file": (
                "test.txt",
                b"sample text",
                "text/plain"
            )
        }
    )

    assert response.status_code == 415


def test_missing_file(client):
    response = client.post("/predict")

    assert response.status_code == 422


def test_oversized_file(client):
    response = client.post(
        "/predict",
        files={
            "file": (
                "large.jpg",
                b"x" * (10 * 1024 * 1024 + 1),
                "image/jpeg"
            )
        }
    )

    assert response.status_code == 413


def test_metrics(client):
    response = client.get("/metrics")

    assert response.status_code == 200

    result = response.json()

    assert "http_requests" in result
    assert "predictions" in result
    assert "total_detections" in result
    assert "average_inference_time_ms" in result
