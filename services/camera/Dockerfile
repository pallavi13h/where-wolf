FROM --platform=$BUILDPLATFORM python:3.13-slim-trixie AS opencv
ARG TARGETARCH
COPY requirements-dev.txt /tmp/opencv-requirements.txt
RUN case "$TARGETARCH" in \
        arm64) wheel_platform=manylinux2014_aarch64 ;; \
        amd64) wheel_platform=manylinux2014_x86_64 ;; \
        *) exit 1 ;; \
    esac \
    && pip install --no-cache-dir --no-compile --no-deps --only-binary=:all: \
        --platform "$wheel_platform" --target /opt/opencv -r /tmp/opencv-requirements.txt

FROM debian:trixie-slim

# Trust the Raspberry Pi repository only through its published keyring.
ADD --checksum=sha256:2e727149d7acb8cc7f604e66d0049161039c8aa1eaf1175e54f9e69d963d60e4 \
    https://archive.raspberrypi.com/debian/pool/main/r/raspberrypi-archive-keyring/raspberrypi-archive-keyring_2025.1+rpt1_all.deb \
    /tmp/raspberrypi-archive-keyring.deb

RUN dpkg -i /tmp/raspberrypi-archive-keyring.deb \
    && rm /tmp/raspberrypi-archive-keyring.deb \
    && apt-get update -o APT::Update::Error-Mode=any \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates \
    && printf '%s\n' \
        'deb [signed-by=/usr/share/keyrings/raspberrypi-archive-keyring.gpg] https://archive.raspberrypi.com/debian trixie main' \
        > /etc/apt/sources.list.d/raspberrypi.list \
    && apt-get update -o APT::Update::Error-Mode=any \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        python3-picamera2 python3-numpy \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10002 --user-group --no-create-home --shell /usr/sbin/nologin camera

WORKDIR /app
COPY --from=opencv /opt/opencv /opt/opencv
COPY main.py live_camera.py service.py ./

ENV PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=/opt/opencv
USER camera
EXPOSE 8002
HEALTHCHECK --interval=10s --timeout=3s --start-period=20s --retries=3 \
    CMD ["python3", "-c", "import os; from urllib.request import urlopen; urlopen('http://127.0.0.1:' + os.getenv('CAMERA_PORT', '8002') + '/health', timeout=2).close()"]
CMD ["python3", "main.py"]
