//! Password authentication, the org directory, and the signed session token.
//!
//! The login hardening (argon2 hashing, the constant-time verify, per-account
//! lockout) comes from `zero-auth`, so id0 gets the same hardening as every
//! 0-suite app. The handlers here own identity *policy* — creating orgs, users,
//! memberships and entitlements, and minting the token apps validate.

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use tower_sessions::Session;
use uuid::Uuid;
use zero_auth::lockout::{self, CheckError};
use zero_auth::{CurrentUser, verify_credential};

use crate::error::AppError;
use crate::routes::AppState;
use crate::token::TokenInput;

// Session keys. (As in grid0/word0, the session read/write is inlined here rather
// than using zero-auth's `session` feature, which pins an older tower-sessions.)
const K_UID: &str = "uid";
const K_ORG: &str = "org";

/// Write the logged-in identity (user + active org) into the session.
async fn set_session(session: &Session, user_id: Uuid, org_id: Uuid) -> Result<(), AppError> {
    let err = || AppError::Internal(anyhow::anyhow!("session write failed"));
    session.insert(K_UID, user_id).await.map_err(|_| err())?;
    session.insert(K_ORG, org_id).await.map_err(|_| err())?;
    Ok(())
}

/// Require an authenticated caller. `tenant_id` carries the active org id — the
/// same `CurrentUser` shape apps use, so the org *is* the suite-wide tenant.
pub async fn require_user(session: &Session) -> Result<CurrentUser, AppError> {
    let user_id: Option<Uuid> = session.get(K_UID).await.unwrap_or(None);
    let org_id: Option<Uuid> = session.get(K_ORG).await.unwrap_or(None);
    match (user_id, org_id) {
        (Some(user_id), Some(org_id)) => Ok(CurrentUser { user_id, tenant_id: org_id }),
        _ => Err(AppError::Unauthorized),
    }
}

#[derive(Serialize)]
pub struct AuthResponse {
    pub user_id: Uuid,
    pub org_id: Uuid,
}

#[derive(Deserialize)]
pub struct SignupReq {
    pub email: String,
    pub display_name: String,
    /// Plaintext password; at least 8 characters.
    pub password: String,
    pub org_name: String,
}

/// Create a new org, its first (admin) user, and seed the org's product
/// entitlements, then start a session. In production a provisioning seeder sets
/// the entitlement *subset* a customer bought; self-signup grants all products so
/// the suite is fully navigable out of the box.
pub async fn signup(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<SignupReq>,
) -> Result<Json<AuthResponse>, AppError> {
    if req.password.len() < 8 {
        return Err(AppError::BadRequest("password too short (min 8)"));
    }
    let email = req.email.trim().to_lowercase();
    if email.is_empty() {
        return Err(AppError::BadRequest("email required"));
    }
    let password_hash = zero_auth::hash_password(&req.password)
        .map_err(|_| AppError::Internal(anyhow::anyhow!("password hashing failed")))?;

    // orgs and users are the global directory (no tenant RLS).
    let org_id: Uuid =
        sqlx::query_scalar("insert into orgs (slug, name) values ($1, $2) returning id")
            .bind(org_slug(&req.org_name))
            .bind(&req.org_name)
            .fetch_one(&state.pool)
            .await?;

    let user_id: Uuid = match sqlx::query_scalar(
        "insert into users (email, display_name, password_hash) values ($1, $2, $3) returning id",
    )
    .bind(&email)
    .bind(&req.display_name)
    .bind(&password_hash)
    .fetch_one(&state.pool)
    .await
    {
        Ok(id) => id,
        Err(e) if is_unique_violation(&e) => {
            return Err(AppError::Conflict("email already registered"));
        }
        Err(e) => return Err(e.into()),
    };

    // memberships + entitlements are tenant data (RLS by org id).
    let mut tx = zero_tenant::begin_tenant(&state.pool, org_id).await?;
    sqlx::query("insert into memberships (org_id, user_id, role) values ($1, $2, 'admin')")
        .bind(org_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "insert into entitlements (org_id, product_key, status) \
         select $1, key, 'active' from products",
    )
    .bind(org_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    set_session(&session, user_id, org_id).await?;
    Ok(Json(AuthResponse { user_id, org_id }))
}

#[derive(Deserialize)]
pub struct LoginReq {
    pub email: String,
    pub password: String,
}

/// Log in with email + password. Hardened per `auth.md`: a per-account lockout, a
/// constant-time verify (`verify_credential`) that spends argon2 time even for an
/// unknown account, and an identical `401` for "no such user" and "wrong password".
pub async fn login(
    State(state): State<AppState>,
    session: Session,
    Json(req): Json<LoginReq>,
) -> Result<Json<AuthResponse>, AppError> {
    let email = req.email.trim().to_lowercase();

    lockout::check(&state.pool, &email).await.map_err(|e| match e {
        CheckError::Locked(l) => AppError::TooManyRequests(Some(l.retry_after.as_secs())),
        CheckError::Db(e) => AppError::Db(e),
    })?;

    let row = sqlx::query("select id, password_hash from users where email = $1")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await?;
    let stored: Option<String> = row.as_ref().and_then(|r| r.get("password_hash"));
    let ok = verify_credential(&req.password, stored.as_deref());

    if !ok {
        lockout::record_failure(&state.pool, &email, lockout::Policy::default()).await?;
        return Err(AppError::Unauthorized);
    }
    let user_id: Uuid = row.map(|r| r.get("id")).ok_or(AppError::Unauthorized)?;
    lockout::clear(&state.pool, &email).await?;

    // The user's active org: their first membership. `begin_as_user` sets
    // `app.user_id`, which the memberships self-view policy allows, so this read
    // works before any org is chosen.
    let mut tx = zero_tenant::begin_as_user(&state.pool, user_id).await?;
    let org_id: Option<Uuid> = sqlx::query_scalar(
        "select org_id from memberships where user_id = $1 order by created_at limit 1",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let org_id = org_id.ok_or(AppError::Forbidden)?;

    set_session(&session, user_id, org_id).await?;
    Ok(Json(AuthResponse { user_id, org_id }))
}

#[derive(Serialize)]
pub struct MeResponse {
    pub user_id: Uuid,
    pub org_id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub entitlements: Vec<String>,
}

/// The current session's identity, active org, role, and the org's entitled products.
pub async fn me(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<MeResponse>, AppError> {
    let u = require_user(&session).await?;
    let ctx = load_context(&state, u.user_id, u.tenant_id).await?;
    Ok(Json(MeResponse {
        user_id: u.user_id,
        org_id: u.tenant_id,
        email: ctx.email,
        display_name: ctx.name,
        role: ctx.role,
        entitlements: ctx.entitlements,
    }))
}

#[derive(Serialize)]
pub struct TokenResponse {
    pub token: String,
}

/// Mint the signed token an app validates against the JWKS. The app reads `sub`,
/// `org` and `entitlements` from it and keeps only a local projection.
pub async fn issue_token(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<TokenResponse>, AppError> {
    let u = require_user(&session).await?;
    let ctx = load_context(&state, u.user_id, u.tenant_id).await?;
    let token = state
        .signer
        .sign(TokenInput {
            user_id: u.user_id,
            org_id: u.tenant_id,
            email: ctx.email,
            name: ctx.name,
            roles: vec![ctx.role],
            entitlements: ctx.entitlements,
        })
        .map_err(AppError::Internal)?;
    Ok(Json(TokenResponse { token }))
}

pub async fn logout(session: Session) -> Result<Json<Value>, AppError> {
    session
        .flush()
        .await
        .map_err(|_| AppError::Internal(anyhow::anyhow!("session flush failed")))?;
    Ok(Json(json!({ "ok": true })))
}

/// The directory facts a token / `me` needs for one (user, org): profile from the
/// global `users` table, role + active entitlements from the tenant-scoped tables.
struct Context {
    email: String,
    name: String,
    role: String,
    entitlements: Vec<String>,
}

async fn load_context(state: &AppState, user_id: Uuid, org_id: Uuid) -> Result<Context, AppError> {
    let profile = sqlx::query("select email, display_name from users where id = $1")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(AppError::Unauthorized)?;

    let mut tx = zero_tenant::begin_tenant(&state.pool, org_id).await?;
    let role: Option<String> =
        sqlx::query_scalar("select role from memberships where user_id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    // RLS scopes entitlements to this org; only active products are navigable.
    let entitlements: Vec<String> = sqlx::query_scalar(
        "select product_key from entitlements where status = 'active' order by product_key",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    // A session whose org the user no longer belongs to is not authorized for it.
    let role = role.ok_or(AppError::Forbidden)?;
    Ok(Context {
        email: profile.get("email"),
        name: profile.get("display_name"),
        role,
        entitlements,
    })
}

/// A URL-safe slug from an org name, with a short random suffix so two orgs with
/// the same name don't collide on the unique `orgs.slug`.
fn org_slug(name: &str) -> String {
    let mut base: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while base.contains("--") {
        base = base.replace("--", "-");
    }
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "org" } else { base };
    let suffix: String = Uuid::new_v4().simple().to_string().chars().take(6).collect();
    format!("{base}-{suffix}")
}

fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .map(|d| d.is_unique_violation())
        .unwrap_or(false)
}
