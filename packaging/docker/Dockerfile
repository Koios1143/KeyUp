# Run from the project root: docker build -f packaging/docker/Dockerfile -t keyup .
FROM node:24-trixie-slim AS web
RUN npm install -g pnpm@12
WORKDIR /src
COPY web/ web/
# The project's pnpm settings point to a disk on the development machine; use the default location
# in the container
RUN cd web && sed -i '/^storeDir:/d' pnpm-workspace.yaml

FROM rust:1.96-trixie AS build
COPY --from=web /usr/local/bin/ /usr/local/bin/
COPY --from=web /usr/local/lib/node_modules/ /usr/local/lib/node_modules/
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY workers/ workers/
COPY scripts/ scripts/
COPY --from=web /src/web/ web/
ENV CARGO_TARGET_DIR=/target
# The container has no sound card, so native audio is not compiled and ALSA is not needed
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/target --mount=type=cache,target=/src/.cache \
    bash scripts/build-wasm.sh \
 && (cd web && pnpm install --frozen-lockfile && node ../scripts/licenses.mjs && pnpm build) \
 && cargo build --release --locked -p kara-server --no-default-features \
 && cp /target/release/karaoke-server /usr/local/bin/karaoke-server

FROM debian:trixie-slim
LABEL org.opencontainers.image.title=KeyUp \
      org.opencontainers.image.description="Turn any song into karaoke. Self-hosted and powered by ML." \
      org.opencontainers.image.source=https://github.com/owenliu0924/KeyUp \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl tini && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 1000 --create-home karaoke && install -d -o karaoke -g karaoke /data
COPY --from=build /usr/local/bin/karaoke-server /usr/local/bin/
USER karaoke
ENV KARAOKE_DATA=/data KARAOKE_BIND=0.0.0.0 KARAOKE_HEADLESS=true KARAOKE_SCENARIO=server UV_LINK_MODE=copy
# Only read by the NVIDIA Container Toolkit. The CUDA libraries come with the PyTorch that is
# downloaded on first use, so the host needs nothing but the driver and the toolkit.
ENV NVIDIA_VISIBLE_DEVICES=all NVIDIA_DRIVER_CAPABILITIES=compute,utility,video
VOLUME /data
EXPOSE 7800 7843
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD curl -fsS http://127.0.0.1:7800/api/v1/info >/dev/null || exit 1
ENTRYPOINT ["tini", "--", "karaoke-server"]
