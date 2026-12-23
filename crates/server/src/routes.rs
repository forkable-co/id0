//! HTTP routes.
//!
//! `/v1/auth/*` is session-based authentication over the org directory.
//! `/v1/session/token` mints the signed token apps validate; `/.well-known/jwks.json`
//! publishes the key they validate it with. All identity state lives in Postgres;
//! the tenant-scoped tables (memberships, entitlements) are reached through
//! `zero_tenant::begin_tenant` so row-level security scopes them by org.

use anyhow::Context;
use axum::extract::State;
use axum::response::Json;
use axum::routing::{get, post};
use axum::Router;
use sqlx::PgPool;
use std::sync::Arc;
use tower_sessions::{ExpiredDeletion, SessionManagerLayer};
use tower_sessions_sqlx_store::PostgresStore;

use crate::token::Signer;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    /// Signs session tokens and publishes the JWKS. Built once at startup.
    pub signer: Arc<Signer>,
}

/// Build the session-manager layer over a Postgres-backed store.
///
/// Sessions live in Postgres (its own `tower_sessions.session` table), so a login
/// survives a restart and is shared across replicas. The table holds only session
/// id → payload (no tenant data), so it needs no RLS.
pub async fn session_layer(
    pool: &PgPool,
    secure_cookies: bool,
) -> anyhow::Result<SessionManagerLayer<PostgresStore>> {
    let store = PostgresStore::new(pool.clone());
    store
        .migrate()
        .await
        .context("creating the session store table")?;

    // One best-effort expiry sweep per process; the delete is idempotent, so
    // overlapping sweeps across replicas are harmless.
    let reaper = store.clone();
    tokio::spawn(async move {
        if let Err(e) = reaper
            .continuously_delete_expired(tokio::time::Duration::from_secs(600))
            .await
        {
            tracing::warn!("session store expiry sweep stopped: {e}");
        }
    });

    Ok(SessionManagerLayer::new(store).with_secure(secure_cookies))
}

pub fn router(
    pool: PgPool,
    signer: Arc<Signer>,
    sessions: SessionManagerLayer<PostgresStore>,
) -> Router {
    let state = AppState { pool, signer };

    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/v1/auth/signup", post(crate::auth::signup))
        .route("/v1/auth/login", post(crate::auth::login))
        .route("/v1/auth/logout", post(crate::auth::logout))
        .route("/v1/auth/me", get(crate::auth::me))
        .route("/v1/session/token", post(crate::auth::issue_token))
        .route("/.well-known/jwks.json", get(jwks))
        .layer(sessions)
        .with_state(state)
}

/// The public JWKS an app fetches to validate id0 tokens.
async fn jwks(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(state.signer.jwks())
}
