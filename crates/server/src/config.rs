//! Process configuration, entirely from the environment (12-factor; Docker-friendly).

/// Server configuration for the identity-api.
pub struct Config {
    /// Address to bind the HTTP server to.
    pub bind_addr: String,
    /// Keycloak base URL, e.g. `http://keycloak:8080` (no trailing slash, no `/realms/...`).
    pub keycloak_url: String,
    /// The realm id0 administers, e.g. `forkable`.
    pub realm: String,
    /// A confidential Keycloak client with a service account that holds the
    /// `realm-management` roles (manage-users, view-users, and the organization
    /// roles). id0 authenticates to the admin REST API as this client
    /// (client_credentials) — never with a human admin password.
    pub admin_client_id: String,
    pub admin_client_secret: String,
    /// The realm role a caller's token must carry to use id0's admin endpoints.
    pub admin_role: String,
    /// The public OIDC issuer a caller's token must carry in `iss` (the
    /// browser-reachable Keycloak), which in a multi-host deploy differs from
    /// `keycloak_url` — the in-cluster base id0 uses for admin calls and JWKS.
    /// Defaults to the `keycloak_url`-derived realm issuer when unset.
    pub token_issuer: String,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let req = |k: &str| -> anyhow::Result<String> {
            std::env::var(k).map_err(|_| anyhow::anyhow!("{k} must be set"))
        };
        let keycloak_url = req("KEYCLOAK_URL")?.trim_end_matches('/').to_string();
        let realm = req("KEYCLOAK_REALM")?;
        // The `iss` callers present is the browser-reachable Keycloak, which in a
        // multi-host deploy differs from the in-cluster KEYCLOAK_URL used for admin
        // calls + JWKS. Falls back to the in-cluster realm issuer when unset.
        let token_issuer = std::env::var("KEYCLOAK_ISSUER")
            .map(|s| s.trim_end_matches('/').to_string())
            .unwrap_or_else(|_| format!("{keycloak_url}/realms/{realm}"));
        Ok(Self {
            bind_addr: std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8099".to_string()),
            keycloak_url,
            realm,
            admin_client_id: req("KEYCLOAK_ADMIN_CLIENT_ID")?,
            admin_client_secret: req("KEYCLOAK_ADMIN_CLIENT_SECRET")?,
            admin_role: std::env::var("ID0_ADMIN_ROLE").unwrap_or_else(|_| "suite-admin".to_string()),
            token_issuer,
        })
    }

    /// The in-cluster realm base id0 uses for JWKS and admin REST calls. The `iss`
    /// callers must present is [`Config::token_issuer`] (public), which may differ.
    pub fn realm_issuer(&self) -> String {
        format!("{}/realms/{}", self.keycloak_url, self.realm)
    }
}
