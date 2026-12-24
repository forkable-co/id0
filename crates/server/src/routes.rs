//! HTTP surface of the identity-api. Every `/v1` route is gated by `require_admin`
//! (a valid Keycloak token carrying the admin realm role); `/health` is open.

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
        .merge(protected)
        .with_state(state)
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
