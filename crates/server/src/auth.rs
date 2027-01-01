//! Gate id0's admin endpoints on a real Keycloak token.
//!
//! A caller presents their Keycloak access token (the suite admin console signs in
//! against the same realm). id0 validates it against the realm's JWKS (RS256 +
//! issuer) and requires the configured admin realm role. id0 does not issue tokens —
//! Keycloak does.

use std::collections::HashMap;

use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;

use crate::error::AppError;

/// The authenticated admin caller.
#[derive(Clone)]
pub struct Admin {
    pub sub: String,
}

/// An authenticated end-user caller: any valid realm token, no admin role required
/// (for acting on one's own account, e.g. setting one's language).
#[derive(Clone)]
pub struct User {
    pub sub: String,
}

pub struct Verifier {
    keys: HashMap<String, DecodingKey>,
    issuer: String,
    admin_role: String,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    realm_access: RealmAccess,
}

#[derive(Deserialize, Default)]
struct RealmAccess {
    #[serde(default)]
    roles: Vec<String>,
}

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Jwk {
    kid: String,
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    e: Option<String>,
}

impl Verifier {
    /// Fetch the realm's JWKS and build a verifier. Called once at startup; Keycloak
    /// key rotation is rare, and a rotation surfaces as a 401 the operator restarts on
    /// (dynamic refresh is a later refinement, as in the apps).
    /// `jwks_base` is where the keys are fetched (the in-cluster realm URL);
    /// `issuer` is the `iss` a caller token must carry (the public realm URL).
    /// They differ in a multi-host deploy.
    pub async fn fetch(jwks_base: &str, issuer: &str, admin_role: String) -> Result<Self, AppError> {
        let url = format!("{jwks_base}/protocol/openid-connect/certs");
        let http = reqwest::Client::builder()
            .build()
            .map_err(|e| AppError::Internal(anyhow::anyhow!("http client: {e}")))?;
        let jwks: Jwks = http
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("fetch JWKS: {e}")))?
            .json()
            .await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("decode JWKS: {e}")))?;
        let mut keys = HashMap::new();
        for k in jwks.keys {
            if let (Some(n), Some(e)) = (k.n, k.e)
                && let Ok(dk) = DecodingKey::from_rsa_components(&n, &e)
            {
                keys.insert(k.kid, dk);
            }
        }
        if keys.is_empty() {
            return Err(AppError::Internal(anyhow::anyhow!("no usable RSA keys in realm JWKS")));
        }
        Ok(Self { keys, issuer: issuer.to_string(), admin_role })
    }

    /// Validate an `Authorization: Bearer <jwt>` value (signature, issuer) and return
    /// its claims. Shared by `authorize` (admin) and `authorize_user` (any user).
    fn validate(&self, header: &str) -> Result<Claims, AppError> {
        let token = header
            .strip_prefix("Bearer ")
            .or_else(|| header.strip_prefix("bearer "))
            .ok_or(AppError::Unauthorized)?
            .trim();
        let kid = decode_header(token).map_err(|_| AppError::Unauthorized)?.kid.ok_or(AppError::Unauthorized)?;
        let key = self.keys.get(&kid).ok_or(AppError::Unauthorized)?;
        let mut v = Validation::new(Algorithm::RS256);
        v.set_issuer(&[&self.issuer]);
        // A Keycloak access token's `aud` varies by client; we authorize on the realm
        // role instead, so don't reject on audience.
        v.validate_aud = false;
        Ok(decode::<Claims>(token, key, &v).map_err(|_| AppError::Unauthorized)?.claims)
    }

    /// Validate an `Authorization: Bearer <jwt>` value and require the admin role.
    pub fn authorize(&self, header: &str) -> Result<Admin, AppError> {
        let claims = self.validate(header)?;
        if !claims.realm_access.roles.iter().any(|r| r == &self.admin_role) {
            return Err(AppError::Forbidden);
        }
        Ok(Admin { sub: claims.sub })
    }

    /// Validate an `Authorization: Bearer <jwt>` value for a plain user (no admin role
    /// required). The returned `sub` is the caller's own Keycloak user id — the only
    /// account a `/v1/me/*` handler may act on.
    pub fn authorize_user(&self, header: &str) -> Result<User, AppError> {
        Ok(User { sub: self.validate(header)?.sub })
    }
}
