# ==========================================
# Stage 1: Build environment
# ==========================================

FROM rust:1.100.0-slim-trixie AS builder

ENV DEBIAN_FRONTEND=noninteractive

ARG BUILD_JOBS=4

ARG NCNN_VERSION=20261020

ARG NCNN_COMMIT=7e36d25cb153092ba87a60530455c7376fedf452


# Install native compilation tools

RUN apt-get update && \
    apt-get install -y --no-install-recommends \
        build-essential \
        cmake \
        ninja-build \
        git \
        pkg-config \
        ca-certificates \
    && rm -rf /var/lib/apt/lists/*


WORKDIR /workspace


# ==========================================
# Download and compile NCNN
# ==========================================

RUN git clone \
    --depth 1 \
    --branch "${NCNN_VERSION}" \
    https://github.com/Tencent/ncnn.git \
    native/ncnn \
    && test "$(git -C native/ncnn rev-parse HEAD)" \
        = "${NCNN_COMMIT}"


RUN cmake \
    -S native/ncnn \
    -B native/build \
    -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX=/workspace/native/install \
    -DNCNN_C_API=ON \
    -DNCNN_VULKAN=OFF \
    -DNCNN_OPENMP=ON \
    -DNCNN_SHARED_LIB=ON \
    -DNCNN_BUILD_TOOLS=OFF \
    -DNCNN_BUILD_EXAMPLES=OFF \
    -DNCNN_BUILD_BENCHMARK=OFF \
    -DNCNN_BUILD_TESTS=OFF \
    -DNCNN_PYTHON=OFF \
    && cmake --build native/build \
        --parallel "${BUILD_JOBS}" \
    && cmake --install native/build


# ==========================================
# Compile Rust application
# ==========================================

COPY Cargo.toml Cargo.lock build.rs ./

COPY src/ ./src/


ENV LD_LIBRARY_PATH=/workspace/native/install/lib


RUN cargo build \
    --release \
    --locked \
    --jobs "${BUILD_JOBS}"


# Remove debugging symbols

RUN strip target/release/where-wolf-detection-rust


# ==========================================
# Stage 2: Production runtime
# ==========================================

FROM debian:trixie-slim AS runtime


ENV DEBIAN_FRONTEND=noninteractive


# Install runtime dependencies only

RUN apt-get update && \
    apt-get install -y --no-install-recommends \
        libstdc++6 \
        libgcc-s1 \
        libgomp1 \
        curl \
    && rm -rf /var/lib/apt/lists/*


# Create non-root application user

RUN groupadd --gid 10001 appuser && \
    useradd \
        --uid 10001 \
        --gid 10001 \
        --no-create-home \
        --shell /usr/sbin/nologin \
        appuser


WORKDIR /app


# Copy compiled Rust executable

COPY --from=builder \
    /workspace/target/release/where-wolf-detection-rust \
    /app/where-wolf-detection-rust


# Copy compiled NCNN shared libraries

COPY --from=builder \
    /workspace/native/install/lib/libncnn.so* \
    /usr/local/lib/


# Register shared libraries

RUN ldconfig


# Copy model artifacts

COPY models/yolo26n_ncnn_model/model.ncnn.param \
    models/yolo26n_ncnn_model/model.ncnn.bin \
    models/yolo26n_ncnn_model/metadata.json \
    /app/models/yolo26n_ncnn_model/


# Application configuration

ENV HOST=0.0.0.0

ENV PORT=8001

ENV MODEL_PATH=/app/models/yolo26n_ncnn_model


# Verify runtime dependencies

RUN ldd /app/where-wolf-detection-rust > /tmp/dependencies.txt \
    && cat /tmp/dependencies.txt \
    && ! grep -q "not found" /tmp/dependencies.txt \
    && rm /tmp/dependencies.txt


USER appuser


EXPOSE 8001


# Container health check

HEALTHCHECK \
    --interval=30s \
    --timeout=5s \
    --start-period=120s \
    --retries=3 \
    CMD curl -fsS http://127.0.0.1:8001/health || exit 1


# Start detection service

CMD ["/app/where-wolf-detection-rust"]