//! id0 backend — the shared identity & org service for the 0 suite.
//!
//! Owns the canonical users, orgs, memberships and per-org product entitlements,
//! and mints the OIDC-forward JWT that every app validates (against the JWKS this
//! service publishes) to learn who the caller is and which org/products they have.
//! Apps keep only a projection — identity policy lives here. See
//! `docs/session-contract.md`.
#![forbid(unsafe_code)]

mod auth;
mod config;
mod error;
mod routes;
mod token;

use std::sync::Arc;

use anyhow::Context;
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cfg = config::Config::from_env()?;

    if cfg.jwt.private_key_pem.is_none() {
        tracing::warn!(
            "ID0_JWT_PRIVATE_KEY_PEM not set: generating an EPHEMERAL dev signing key. \
             Tokens won't survive a restart or validate across replicas — set a stable \
             key in production."
        );
    }
    let signer = Arc::new(token::Signer::new(
        cfg.jwt.private_key_pem.as_deref(),
        cfg.jwt.issuer.clone(),
        cfg.jwt.audience.clone(),
        cfg.jwt.ttl_secs,
    )?);

    let pool = PgPoolOptions::new()
        .max_connections(cfg.max_connections)
        .connect(&cfg.database_url)
        .await
        .context("connecting to Postgres")?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("running migrations")?;

    let sessions = routes::session_layer(&pool, cfg.secure_cookies).await?;
    let app = routes::router(pool, signer, sessions);

    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr)
        .await
        .with_context(|| format!("binding {}", cfg.bind_addr))?;
    tracing::info!("id0-server listening on http://{}", cfg.bind_addr);

    axum::serve(listener, app).await.context("server error")?;
    Ok(())
}
