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
COPY static ./static
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=where-wolf-dashboard-target,sharing=locked \
    target="$(cat /rust-target)" \
    && cargo --config "target.$target.linker=\"$(cat /rust-linker)\"" \
        build --release --locked --target "$target" \
    && install -D "target/$target/release/where-wolf-dashboard" /out/where-wolf-dashboard

FROM debian:trixie-slim
COPY --from=build /out/where-wolf-dashboard /usr/local/bin/where-wolf-dashboard
USER 10004:10004
EXPOSE 8080
HEALTHCHECK --interval=10s --timeout=3s --start-period=10s --retries=3 \
    CMD ["where-wolf-dashboard", "healthcheck"]
ENTRYPOINT ["where-wolf-dashboard"]
