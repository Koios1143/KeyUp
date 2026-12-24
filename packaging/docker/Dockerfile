# 在專案根目錄執行：docker build -f packaging/docker/Dockerfile -t karaoke-server .
FROM node:24-trixie-slim AS web
RUN npm install -g pnpm@12
WORKDIR /src
COPY web/ web/
# 專案的 pnpm 設定指向開發機的磁碟，容器內改用預設位置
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
# 容器裡沒有音效卡，不編譯原生音訊，也就不需要 ALSA
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/target --mount=type=cache,target=/src/.cache \
    bash scripts/build-wasm.sh \
 && (cd web && pnpm install --frozen-lockfile && node ../scripts/licenses.mjs && pnpm build) \
 && cargo build --release --locked -p kara-server --no-default-features \
 && cp /target/release/karaoke-server /usr/local/bin/karaoke-server

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl tini && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 1000 --create-home karaoke && install -d -o karaoke -g karaoke /data
COPY --from=build /usr/local/bin/karaoke-server /usr/local/bin/
USER karaoke
ENV KARAOKE_DATA=/data KARAOKE_BIND=0.0.0.0 KARAOKE_HEADLESS=true KARAOKE_SCENARIO=server UV_LINK_MODE=copy
VOLUME /data
EXPOSE 7800 7843
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD curl -fsS http://127.0.0.1:7800/api/v1/info >/dev/null || exit 1
ENTRYPOINT ["tini", "--", "karaoke-server"]
