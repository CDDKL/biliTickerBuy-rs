# syntax=docker/dockerfile:1

FROM node:24-bookworm-slim AS webui
WORKDIR /src
RUN corepack enable && corepack prepare pnpm@12.11.2 --activate
COPY package.json pnpm-workspace.yaml pnpm-lock.yaml tsconfig.json vite.config.ts ./
COPY apps/webui/package.json apps/webui/package.json
RUN pnpm install --frozen-lockfile
COPY apps/webui apps/webui
RUN pnpm exec vp run webui#build

FROM rust:1-bookworm AS backend
WORKDIR /src
COPY Cargo.toml Cargo.lock LICENSE ./
COPY crates crates
RUN cargo build --release --locked -p btb-server -p btb-cli

FROM debian:bookworm-slim
RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates tzdata && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=backend /src/target/release/btb-server /app/btb-server
COPY --from=backend /src/target/release/btb /app/btb
COPY --from=webui /src/apps/webui/dist /app/web
COPY LICENSE README.md ./

ENV BTB_BIND=0.0.0.0:7860 \
    BTB_WEB_DIST=/app/web \
    BTB_DATA_DIR=/data

VOLUME ["/data"]
EXPOSE 7860

CMD ["/app/btb-server"]
