FROM python:3.13-slim-trixie

# Environment configuration
ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PIP_NO_CACHE_DIR=1 \
    HOST=0.0.0.0 \
    PORT=8001

WORKDIR /app

# Install required system libraries
RUN apt-get update && \
    apt-get install -y --no-install-recommends \
    libgl1 \
    libglib2.0-0t64 \
    libgomp1 \
    && rm -rf /var/lib/apt/lists/*

# Install Python dependencies
COPY requirements.txt .

RUN python -m pip install --upgrade pip && \
    python -m pip install -r requirements.txt && \
    python -m pip check

# Verify that heavyweight frameworks are absent
RUN python -c "import importlib.util; \
    assert importlib.util.find_spec('torch') is None; \
    assert importlib.util.find_spec('torchvision') is None; \
    assert importlib.util.find_spec('ultralytics') is None"

# Verify production imports
RUN python -c "import ncnn, cv2, numpy, yaml, fastapi"

# Create non-root application user
RUN groupadd --gid 10001 appuser && \
    useradd --uid 10001 --gid 10001 \
    --create-home appuser && \
    chown -R appuser:appuser /app

# Copy application
COPY --chown=appuser:appuser app/ ./app/

# Copy model artifacts
COPY --chown=appuser:appuser \
    models/yolo26n_ncnn_model/ \
    ./models/yolo26n_ncnn_model/

COPY --chown=appuser:appuser \
    models/metadata.json \
    ./models/metadata.json

USER appuser

EXPOSE 8001

# Health monitoring
HEALTHCHECK --interval=30s \
    --timeout=5s \
    --start-period=120s \
    --retries=3 \
    CMD python -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8001/health', timeout=3)"

# Start inference service
CMD ["python", "-m", "app.main"]