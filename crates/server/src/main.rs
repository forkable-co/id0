//! id0 — the suite identity-api.
//!
//! A thin service over Keycloak's admin REST API. Keycloak owns users, credentials,
//! sessions and tokens; id0 exposes the suite-shaped operations the admin console
//! needs — create/list Organizations (tenants), manage members and invites, and set
//! each org's product entitlements (stored as a Keycloak Organization attribute, so
//! they ride the access token the apps already read). See
//! 0-contrib `docs/identity-architecture.md`.
#![forbid(unsafe_code)]

mod auth;
mod config;
mod error;
mod keycloak;
mod routes;

use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cfg = config::Config::from_env()?;
    let issuer = cfg.realm_issuer();

    let kc = Arc::new(keycloak::Keycloak::new(
        cfg.keycloak_url.clone(),
        cfg.realm.clone(),
        cfg.admin_client_id.clone(),
        cfg.admin_client_secret.clone(),
    )?);

    let verifier = Arc::new(auth::Verifier::fetch(&issuer, &cfg.token_issuer, cfg.admin_role.clone()).await?);
    tracing::info!(
        "id0 identity-api ready: realm {} at {} (admin role '{}')",
        cfg.realm,
        cfg.keycloak_url,
        cfg.admin_role
    );

    let app = routes::router(routes::AppState { kc, verifier });

    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await?;
    tracing::info!("id0-server listening on http://{}", cfg.bind_addr);
    axum::serve(listener, app).await?;
    Ok(())
}
