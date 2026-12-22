FROM rust:1.91-bookworm@sha256:c1e5f19e773b7878c3f7a805dd00a495e747acbdc76fb2337a4ebf0418896b33 AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock build.rs ./
COPY migrations migrations
COPY src src
ARG EASYAPI_BUILD_FEATURES=""
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/build/target EASYAPI_BUILD_TYPE=release cargo build --locked --release --features "$EASYAPI_BUILD_FEATURES" --bin easyapi && cp target/release/easyapi /usr/local/bin/easyapi

FROM node:22-bookworm-slim@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee AS web
WORKDIR /project/frontend
RUN npm install --global pnpm@10.24.0
COPY frontend/package.json frontend/pnpm-lock.yaml frontend/pnpm-workspace.yaml frontend/.npmrc ./
RUN --mount=type=cache,target=/pnpm/store pnpm install --store-dir=/pnpm/store --ignore-scripts --frozen-lockfile
COPY docs/legal /project/docs/legal
COPY frontend ./
RUN pnpm exec vite build --logLevel error

FROM debian:bookworm-slim@sha256:734a72b3d6142a71993b4bc580ca01d8ca687f77a2c422d96a961d3376b179bc
RUN apt-get update && apt-get install -y --no-install-recommends libssl3 ca-certificates && rm -rf /var/lib/apt/lists/*
RUN install -d -o 10001 -g 10001 -m 0700 /data /var/lib/easyapi-runtime
COPY --from=build /usr/local/bin/easyapi /usr/local/lib/easyapi/easyapi
RUN sha256sum /usr/local/lib/easyapi/easyapi | cut -d' ' -f1 > /usr/local/lib/easyapi/image.sha256
COPY --chmod=0755 scripts/docker-entrypoint.sh /usr/local/bin/easyapi
COPY src/personal_keys/gateway/model_list/profiles/LICENSE src/personal_keys/gateway/model_list/profiles/NOTICE /usr/share/doc/easyapi/openai-codex/
COPY src/gateway-core/LICENSE src/gateway-core/NOTICE /usr/share/doc/easyapi/codex-proxy-rs/
COPY src/modeltrace/LICENSE /usr/share/doc/easyapi/modeltrace/LICENSE
COPY --from=web /project/frontend/dist /srv/web
ENV EASYAPI_DATA_DIR=/data EASYAPI_WEB_DIR=/srv/web EASYAPI_BIND=0.0.0.0:8080
# Backup compression and restore staging need private writable temporary files on read-only hosts.
ENV SQLITE_TMPDIR=/data TMPDIR=/data
VOLUME ["/var/lib/easyapi-runtime"]
USER 10001:10001
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/easyapi"]
