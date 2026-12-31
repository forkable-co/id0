//! A thin client over Keycloak's admin REST API.
//!
//! id0 holds no identity state of its own — it administers the realm's users,
//! Organizations and per-org product entitlements through Keycloak. It authenticates
//! as a confidential client's service account (client_credentials) and caches the
//! admin access token until shortly before it expires.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex;

use crate::error::AppError;

/// The product-entitlements attribute key on a Keycloak Organization.
const ENTITLEMENTS_ATTR: &str = "entitlements";
/// The user attribute holding the suite-wide language preference; the realm maps it
/// into the `locale` token claim (a custom attribute, since Keycloak reserves `locale`).
const LOCALE_ATTR: &str = "suiteLocale";

pub struct Keycloak {
    http: reqwest::Client,
    base: String,
    realm: String,
    client_id: String,
    client_secret: String,
    token: Mutex<Option<CachedToken>>,
}

struct CachedToken {
    value: String,
    expires_at: Instant,
}

/// An org as id0 exposes it (a projection of Keycloak's OrganizationRepresentation).
#[derive(Serialize)]
pub struct Org {
    pub id: String,
    pub name: String,
    pub entitlements: Vec<String>,
}

/// A member as id0 exposes it (a projection of Keycloak's UserRepresentation).
#[derive(Serialize)]
pub struct Member {
    pub id: String,
    pub email: Option<String>,
    pub name: Option<String>,
    pub enabled: bool,
}

#[derive(Deserialize)]
struct TokenResp {
    access_token: String,
    expires_in: u64,
}

/// Keycloak's OrganizationRepresentation (the fields id0 reads/writes).
#[derive(Serialize, Deserialize, Default)]
struct KcOrg {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    alias: Option<String>,
    #[serde(default)]
    enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    domains: Vec<KcDomain>,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    attributes: std::collections::HashMap<String, Vec<String>>,
}

#[derive(Serialize, Deserialize)]
struct KcDomain {
    name: String,
    #[serde(default)]
    verified: bool,
}

#[derive(Deserialize)]
struct KcUser {
    id: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default, rename = "firstName")]
    first_name: Option<String>,
    #[serde(default, rename = "lastName")]
    last_name: Option<String>,
    #[serde(default)]
    enabled: bool,
}

impl KcOrg {
    fn into_org(self) -> Org {
        let entitlements = self.attributes.get(ENTITLEMENTS_ATTR).cloned().unwrap_or_default();
        Org { id: self.id.unwrap_or_default(), name: self.name, entitlements }
    }
}

fn slug(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

impl Keycloak {
    pub fn new(
        base: String,
        realm: String,
        client_id: String,
        client_secret: String,
    ) -> Result<Self, AppError> {
        let http = reqwest::Client::builder()
            .build()
            .map_err(|e| AppError::Internal(anyhow::anyhow!("http client: {e}")))?;
        Ok(Self { http, base, realm, client_id, client_secret, token: Mutex::new(None) })
    }

    fn admin_base(&self) -> String {
        format!("{}/admin/realms/{}", self.base, self.realm)
    }

    /// A valid admin access token, minted (and cached) via client_credentials.
    async fn token(&self) -> Result<String, AppError> {
        let mut guard = self.token.lock().await;
        if let Some(c) = guard.as_ref()
            && Instant::now() < c.expires_at
        {
            return Ok(c.value.clone());
        }
        let url = format!("{}/realms/{}/protocol/openid-connect/token", self.base, self.realm);
        let resp = self
            .http
            .post(&url)
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
            ])
            .send()
            .await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("keycloak token request: {e}")))?;
        if !resp.status().is_success() {
            let s = resp.status();
            return Err(AppError::Internal(anyhow::anyhow!("keycloak admin auth failed: {s}")));
        }
        let tok: TokenResp = resp
            .json()
            .await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("keycloak token decode: {e}")))?;
        let expires_at = Instant::now() + Duration::from_secs(tok.expires_in.saturating_sub(30));
        *guard = Some(CachedToken { value: tok.access_token.clone(), expires_at });
        Ok(tok.access_token)
    }

    async fn req(&self, method: reqwest::Method, url: &str) -> Result<reqwest::RequestBuilder, AppError> {
        let token = self.token().await?;
        Ok(self.http.request(method, url).bearer_auth(token))
    }

    /// Turn a non-2xx response into the matching AppError; return the response on 2xx.
    async fn ok(resp: reqwest::Response, ctx: &str) -> Result<reqwest::Response, AppError> {
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let body = resp.text().await.unwrap_or_default();
        tracing::warn!("{ctx}: keycloak returned {status}: {body}");
        match status.as_u16() {
            404 => Err(AppError::NotFound),
            409 => Err(AppError::Conflict("resource already exists")),
            400 | 422 => Err(AppError::BadRequest("keycloak rejected the request")),
            _ => Err(AppError::Internal(anyhow::anyhow!("{ctx}: keycloak returned {status}"))),
        }
    }

    // ---- Organizations --------------------------------------------------------

    pub async fn list_orgs(&self) -> Result<Vec<Org>, AppError> {
        let url = format!("{}/organizations?briefRepresentation=false&max=1000", self.admin_base());
        let resp = self.req(reqwest::Method::GET, &url).await?.send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("list orgs: {e}")))?;
        let resp = Self::ok(resp, "list orgs").await?;
        let orgs: Vec<KcOrg> = resp.json().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("list orgs decode: {e}")))?;
        Ok(orgs.into_iter().map(KcOrg::into_org).collect())
    }

    pub async fn create_org(&self, name: &str, entitlements: &[String]) -> Result<String, AppError> {
        let alias = slug(name);
        let mut attributes = std::collections::HashMap::new();
        attributes.insert(ENTITLEMENTS_ATTR.to_string(), entitlements.to_vec());
        let body = KcOrg {
            id: None,
            name: name.to_string(),
            alias: Some(alias.clone()),
            enabled: true,
            // Keycloak's admin UI requires a domain; the REST API is happier with one
            // too. id0 seeds a placeholder the operator can replace with a real domain.
            domains: vec![KcDomain { name: format!("{alias}.suite.local"), verified: false }],
            attributes,
        };
        let url = format!("{}/organizations", self.admin_base());
        let resp = self.req(reqwest::Method::POST, &url).await?.json(&body).send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("create org: {e}")))?;
        let resp = Self::ok(resp, "create org").await?;
        Ok(location_id(&resp))
    }

    pub async fn get_org(&self, id: &str) -> Result<Org, AppError> {
        let url = format!("{}/organizations/{id}", self.admin_base());
        let resp = self.req(reqwest::Method::GET, &url).await?.send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("get org: {e}")))?;
        let resp = Self::ok(resp, "get org").await?;
        let org: KcOrg = resp.json().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("get org decode: {e}")))?;
        Ok(org.into_org())
    }

    pub async fn set_entitlements(&self, id: &str, entitlements: &[String]) -> Result<Org, AppError> {
        // Read-modify-write: fetch the full rep, replace the attribute, PUT it back.
        let url = format!("{}/organizations/{id}", self.admin_base());
        let resp = self.req(reqwest::Method::GET, &url).await?.send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("get org: {e}")))?;
        let resp = Self::ok(resp, "get org").await?;
        let mut org: KcOrg = resp.json().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("get org decode: {e}")))?;
        org.attributes.insert(ENTITLEMENTS_ATTR.to_string(), entitlements.to_vec());
        let resp = self.req(reqwest::Method::PUT, &url).await?.json(&org).send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("update org: {e}")))?;
        Self::ok(resp, "update org").await?;
        self.get_org(id).await
    }

    // ---- Members --------------------------------------------------------------

    pub async fn list_members(&self, org_id: &str) -> Result<Vec<Member>, AppError> {
        let url = format!("{}/organizations/{org_id}/members?max=1000", self.admin_base());
        let resp = self.req(reqwest::Method::GET, &url).await?.send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("list members: {e}")))?;
        let resp = Self::ok(resp, "list members").await?;
        let users: Vec<KcUser> = resp.json().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("list members decode: {e}")))?;
        Ok(users.into_iter().map(|u| Member {
            id: u.id,
            email: u.email,
            name: match (u.first_name, u.last_name) {
                (Some(f), Some(l)) => Some(format!("{f} {l}")),
                (Some(f), None) => Some(f),
                (None, Some(l)) => Some(l),
                (None, None) => None,
            },
            enabled: u.enabled,
        }).collect())
    }

    /// Create a user in the realm and add them to the org. Returns the user id.
    pub async fn add_member(
        &self,
        org_id: &str,
        email: &str,
        name: Option<&str>,
    ) -> Result<String, AppError> {
        let (first, last) = match name {
            Some(n) => n.split_once(' ').map(|(f, l)| (f.to_string(), l.to_string()))
                .unwrap_or_else(|| (n.to_string(), String::new())),
            None => (email.to_string(), String::new()),
        };
        let user = json!({
            "username": email,
            "email": email,
            "firstName": first,
            "lastName": last,
            "enabled": true,
            "emailVerified": false,
        });
        let url = format!("{}/users", self.admin_base());
        let resp = self.req(reqwest::Method::POST, &url).await?.json(&user).send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("create user: {e}")))?;
        let resp = Self::ok(resp, "create user").await?;
        let user_id = location_id(&resp);

        // Add the (just-created) user to the organization. Keycloak expects the raw
        // user id as the JSON request body.
        let url = format!("{}/organizations/{org_id}/members", self.admin_base());
        let resp = self.req(reqwest::Method::POST, &url).await?.json(&user_id).send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("add member: {e}")))?;
        Self::ok(resp, "add member").await?;
        Ok(user_id)
    }

    /// Remove a user's membership of an organization (does not delete the user).
    pub async fn remove_member(&self, org_id: &str, user_id: &str) -> Result<(), AppError> {
        let url = format!("{}/organizations/{org_id}/members/{user_id}", self.admin_base());
        let resp = self.req(reqwest::Method::DELETE, &url).await?.send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("remove member: {e}")))?;
        Self::ok(resp, "remove member").await?;
        Ok(())
    }

    // ---- Current user ---------------------------------------------------------

    /// Set a user's suite-wide language preference — the `suiteLocale` attribute the
    /// realm maps into the `locale` token claim every app reads. Read-modify-write the
    /// full user representation (as raw JSON) so no other attribute is clobbered.
    pub async fn set_user_locale(&self, user_id: &str, locale: &str) -> Result<(), AppError> {
        let url = format!("{}/users/{user_id}", self.admin_base());
        let resp = self.req(reqwest::Method::GET, &url).await?.send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("get user: {e}")))?;
        let resp = Self::ok(resp, "get user").await?;
        let mut user: serde_json::Value = resp.json().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("get user decode: {e}")))?;
        match user.get_mut("attributes").and_then(|a| a.as_object_mut()) {
            Some(attrs) => {
                attrs.insert(LOCALE_ATTR.to_string(), json!([locale]));
            }
            None => {
                user["attributes"] = json!({ LOCALE_ATTR: [locale] });
            }
        }
        let resp = self.req(reqwest::Method::PUT, &url).await?.json(&user).send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("update user: {e}")))?;
        Self::ok(resp, "update user locale").await?;
        Ok(())
    }

    /// Delete an organization.
    pub async fn delete_org(&self, id: &str) -> Result<(), AppError> {
        let url = format!("{}/organizations/{id}", self.admin_base());
        let resp = self.req(reqwest::Method::DELETE, &url).await?.send().await
            .map_err(|e| AppError::Internal(anyhow::anyhow!("delete org: {e}")))?;
        Self::ok(resp, "delete org").await?;
        Ok(())
    }
}

/// Extract the created resource's id from a 201's `Location` header.
fn location_id(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.rsplit('/').next())
        .unwrap_or_default()
        .to_string()
}
