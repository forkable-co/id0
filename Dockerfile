# syntax=docker/dockerfile:1
# id0 — the 0-suite identity & org service. Server-only (no SPA; the suite shell
# lives in each app / the gateway), so a plain multi-stage Rust build + slim runtime.

# --- Stage 1: build the server ---------------------------------------------------
FROM rust:1-bookworm AS build
WORKDIR /src
RUN apt-get update \
 && apt-get install -y --no-install-recommends build-essential pkg-config \
 && rm -rf /var/lib/apt/lists/*
COPY . .
RUN cargo build --release -p id0-server

# --- Stage 2: runtime ------------------------------------------------------------
FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 id0
COPY --from=build /src/target/release/id0-server /usr/local/bin/id0-server
USER id0
EXPOSE 8099
# DATABASE_URL has no default (a secret; naming.md §8) — provide it at runtime,
# pointed at the NOSUPERUSER app role so RLS is enforced. Set ID0_JWT_PRIVATE_KEY_PEM
# in production too; without it id0 signs with an ephemeral key generated at startup.
ENV BIND_ADDR=0.0.0.0:8099 \
    MAX_CONNECTIONS=10
ENTRYPOINT ["id0-server"]
