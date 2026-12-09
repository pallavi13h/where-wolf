FROM --platform=$BUILDPLATFORM rust:1.100-slim-trixie AS build
ARG BUILDARCH
ARG TARGETARCH
WORKDIR /src
RUN case "$TARGETARCH" in \
        arm64) target=aarch64-unknown-linux-gnu; linker=aarch64-linux-gnu-gcc; packages="gcc-aarch64-linux-gnu libc6-dev-arm64-cross" ;; \
        amd64) target=x86_64-unknown-linux-gnu; linker=x86_64-linux-gnu-gcc; packages="gcc-x86-64-linux-gnu libc6-dev-amd64-cross" ;; \
        *) exit 1 ;; \
    esac \
    && if [ "$BUILDARCH" != "$TARGETARCH" ]; then \
        apt-get update -o APT::Update::Error-Mode=any \
        && apt-get install -y --no-install-recommends $packages \
        && rm -rf /var/lib/apt/lists/*; \
    fi \
    && rustup target add "$target" \
    && printf '%s\n' "$target" > /rust-target \
    && printf '%s\n' "$linker" > /rust-linker

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY fixtures ./fixtures
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    target="$(cat /rust-target)" \
    && cargo --config "target.$target.linker=\"$(cat /rust-linker)\"" \
        build --release --locked --target "$target" \
    && install -D "target/$target/release/where-wolf-camera" /out/where-wolf-camera

FROM debian:trixie-slim
# Reuse the archived keyring already verified for the Python reference image.
ADD --checksum=sha256:2e727149d7acb8cc7f604e66d0049161039c8aa1eaf1175e54f9e69d963d60e4 \
    https://archive.raspberrypi.com/debian/pool/main/r/raspberrypi-archive-keyring/raspberrypi-archive-keyring_2025.1+rpt1_all.deb \
    /tmp/raspberrypi-archive-keyring.deb
RUN dpkg -i /tmp/raspberrypi-archive-keyring.deb \
    && rm /tmp/raspberrypi-archive-keyring.deb \
    && apt-get update -o APT::Update::Error-Mode=any \
    && apt-get install -y --no-install-recommends ca-certificates \
    && printf '%s\n' \
       'deb [signed-by=/usr/share/keyrings/raspberrypi-archive-keyring.gpg] https://archive.raspberrypi.com/debian trixie main' \
       > /etc/apt/sources.list.d/raspberrypi.list \
    && apt-get update -o APT::Update::Error-Mode=any \
    && apt-get install -y --no-install-recommends librpicam-app1 libcamera-ipa libdrm2 \
    # The core package also ships Python utilities. Extract the C++ camera binary.
    && mkdir /tmp/rpicam \
    && cd /tmp/rpicam \
    && apt-get download "rpicam-apps-core=$(dpkg-query -W -f='${Version}' librpicam-app1)" \
    && dpkg-deb -x ./rpicam-apps-core_*.deb ./core \
    && install -m 755 ./core/usr/bin/rpicam-vid /usr/local/bin/rpicam-vid \
    && ldd /usr/local/bin/rpicam-vid > /tmp/rpicam/links \
    && ! grep -F 'not found' /tmp/rpicam/links \
    && cd / \
    && rm -rf /tmp/rpicam \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10002 --user-group --no-create-home --shell /usr/sbin/nologin camera

COPY --from=build /out/where-wolf-camera /usr/local/bin/where-wolf-camera
USER camera
EXPOSE 8002
HEALTHCHECK --interval=10s --timeout=3s --start-period=20s --retries=3 \
    CMD ["where-wolf-camera", "healthcheck"]
ENTRYPOINT ["where-wolf-camera"]
