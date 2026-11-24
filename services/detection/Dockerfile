FROM python:3.13-slim-trixie

# Environment configuration
ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PIP_NO_CACHE_DIR=1 \
    YOLO_CONFIG_DIR=/app/.ultralytics \
    HOST=0.0.0.0 \
    PORT=8001

WORKDIR /app

# System dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    libgl1 \
    libglib2.0-0t64 \
    libgomp1 \
    && rm -rf /var/lib/apt/lists/*

# Install Python dependencies
COPY requirements.txt .

RUN python -m pip install --upgrade pip

# Install CPU-only PyTorch and TorchVision
RUN python -m pip install torch torchvision \
    --index-url https://download.pytorch.org/whl/cpu

# Install remaining dependencies
RUN python -m pip install -r requirements.txt && \
    python -m pip check

# Verify CPU-only PyTorch
RUN python -c "import torch; assert torch.version.cuda is None; print('CPU-only PyTorch:', torch.__version__)"

# Create non-root user
RUN groupadd --gid 10001 appuser && \
    useradd --uid 10001 --gid 10001 --create-home appuser && \
    mkdir -p /app/.ultralytics && \
    chown -R appuser:appuser /app

# Copy application and model
COPY --chown=appuser:appuser app/ ./app/

COPY --chown=appuser:appuser \
    models/yolo11n_ncnn_model/ \
    ./models/yolo11n_ncnn_model/

COPY --chown=appuser:appuser \
    models/metadata.json ./models/metadata.json

USER appuser

EXPOSE 8001

# Container health check
HEALTHCHECK --interval=30s --timeout=5s \
    --start-period=120s --retries=3 \
    CMD python -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8001/health', timeout=3)"

# Start inference service
CMD ["python", "-m", "app.main"]
