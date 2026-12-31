//! HTTP surface of the identity-api. The `/v1/orgs/*` admin routes are gated by
//! `require_admin` (a valid Keycloak token carrying the admin realm role). `/health`
//! is open, and `/v1/me/*` self-authorizes the caller (any valid realm token) to act
//! on their own account only.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::StatusCode,
    http::header::AUTHORIZATION,
    middleware::{self, Next},
    response::Response,
    routing::{get, put},
};
use serde::Deserialize;

use crate::{
    auth::Verifier,
    error::AppError,
    keycloak::{Keycloak, Member, Org},
};

#[derive(Clone)]
pub struct AppState {
    pub kc: Arc<Keycloak>,
    pub verifier: Arc<Verifier>,
}

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/v1/orgs", get(list_orgs).post(create_org))
        .route("/v1/orgs/{id}", get(get_org).delete(delete_org))
        .route("/v1/orgs/{id}/entitlements", put(set_entitlements))
        .route("/v1/orgs/{id}/members", get(list_members).post(add_member))
        .route("/v1/orgs/{id}/members/{user_id}", axum::routing::delete(remove_member))
        .layer(middleware::from_fn_with_state(state.clone(), require_admin));
    Router::new()
        .route("/health", get(|| async { "ok" }))
        // A user acting on their OWN account — any valid realm token, no admin role.
        // The handler authorizes the caller and only ever writes their own `sub`.
        .route("/v1/me/locale", put(set_my_locale))
        .merge(protected)
        .with_state(state)
}

#[derive(Deserialize)]
struct SetLocale {
    locale: String,
}

/// `PUT /v1/me/locale` — set the caller's own suite-wide language preference. Writes
/// the Keycloak `suiteLocale` attribute (→ the `locale` token claim every app reads),
/// so the choice follows the user across the suite. Authorized by the caller's token;
/// it can only ever change the caller's own account.
async fn set_my_locale(
    State(s): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<SetLocale>,
) -> Result<StatusCode, AppError> {
    let header = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or(AppError::Unauthorized)?;
    let user = s.verifier.authorize_user(header)?;
    let locale = body.locale.trim();
    // A short BCP-47-ish code only (letters, digits, dash) — never write junk to the directory.
    if locale.is_empty()
        || locale.len() > 35
        || !locale.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(AppError::BadRequest("invalid locale code"));
    }
    s.kc.set_user_locale(&user.sub, locale).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn require_admin(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let header = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or(AppError::Unauthorized)?;
    let admin = state.verifier.authorize(header)?;
    tracing::debug!(caller = %admin.sub, "authorized admin request");
    req.extensions_mut().insert(admin);
    Ok(next.run(req).await)
}

async fn list_orgs(State(s): State<AppState>) -> Result<Json<Vec<Org>>, AppError> {
    Ok(Json(s.kc.list_orgs().await?))
}

#[derive(Deserialize)]
struct CreateOrg {
    name: String,
    #[serde(default)]
    entitlements: Vec<String>,
}

async fn create_org(
    State(s): State<AppState>,
    Json(b): Json<CreateOrg>,
) -> Result<Json<Org>, AppError> {
    if b.name.trim().is_empty() {
        return Err(AppError::BadRequest("name is required"));
    }
    let id = s.kc.create_org(b.name.trim(), &b.entitlements).await?;
    Ok(Json(s.kc.get_org(&id).await?))
}

async fn get_org(State(s): State<AppState>, Path(id): Path<String>) -> Result<Json<Org>, AppError> {
    Ok(Json(s.kc.get_org(&id).await?))
}

#[derive(Deserialize)]
struct SetEntitlements {
    entitlements: Vec<String>,
}

async fn set_entitlements(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(b): Json<SetEntitlements>,
) -> Result<Json<Org>, AppError> {
    Ok(Json(s.kc.set_entitlements(&id, &b.entitlements).await?))
}

async fn list_members(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<Member>>, AppError> {
    Ok(Json(s.kc.list_members(&id).await?))
}

#[derive(Deserialize)]
struct AddMember {
    email: String,
    #[serde(default)]
    name: Option<String>,
}

async fn add_member(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(b): Json<AddMember>,
) -> Result<Json<serde_json::Value>, AppError> {
    if b.email.trim().is_empty() {
        return Err(AppError::BadRequest("email is required"));
    }
    let user_id = s.kc.add_member(&id, b.email.trim(), b.name.as_deref()).await?;
    Ok(Json(serde_json::json!({ "id": user_id })))
}

async fn delete_org(State(s): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, AppError> {
    s.kc.delete_org(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_member(
    State(s): State<AppState>,
    Path((id, user_id)): Path<(String, String)>,
) -> Result<StatusCode, AppError> {
    s.kc.remove_member(&id, &user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
