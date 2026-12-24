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
# id0 holds no data — it administers Keycloak. Provide at runtime (all required
# except the role): KEYCLOAK_URL, KEYCLOAK_REALM, KEYCLOAK_ADMIN_CLIENT_ID,
# KEYCLOAK_ADMIN_CLIENT_SECRET (a secret), and optionally ID0_ADMIN_ROLE.
ENV BIND_ADDR=0.0.0.0:8099
ENTRYPOINT ["id0-server"]
