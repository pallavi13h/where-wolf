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
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    target="$(cat /rust-target)" \
    && cargo --config "target.$target.linker=\"$(cat /rust-linker)\"" \
        build --release --locked --target "$target" \
    && install -D "target/$target/release/where-wolf-event-manager" /out/where-wolf-event-manager

FROM debian:trixie-slim
RUN apt-get update -o APT::Update::Error-Mode=any \
    && apt-get install -y --no-install-recommends alsa-utils \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10003 --user-group --no-create-home --shell /usr/sbin/nologin events \
    && install -d -o events -g events /data/gallery /audio
COPY --from=build /out/where-wolf-event-manager /usr/local/bin/where-wolf-event-manager
USER events
EXPOSE 8003
HEALTHCHECK --interval=10s --timeout=3s --start-period=10s --retries=3 \
    CMD ["where-wolf-event-manager", "healthcheck"]
ENTRYPOINT ["where-wolf-event-manager"]
