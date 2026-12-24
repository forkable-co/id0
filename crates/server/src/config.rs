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
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let req = |k: &str| -> anyhow::Result<String> {
            std::env::var(k).map_err(|_| anyhow::anyhow!("{k} must be set"))
        };
        let keycloak_url = req("KEYCLOAK_URL")?.trim_end_matches('/').to_string();
        Ok(Self {
            bind_addr: std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8099".to_string()),
            keycloak_url,
            realm: req("KEYCLOAK_REALM")?,
            admin_client_id: req("KEYCLOAK_ADMIN_CLIENT_ID")?,
            admin_client_secret: req("KEYCLOAK_ADMIN_CLIENT_SECRET")?,
            admin_role: std::env::var("ID0_ADMIN_ROLE").unwrap_or_else(|_| "suite-admin".to_string()),
        })
    }

    /// The OIDC issuer of this realm — the `iss` a caller token must carry, and the
    /// base for the JWKS and token endpoints.
    pub fn realm_issuer(&self) -> String {
        format!("{}/realms/{}", self.keycloak_url, self.realm)
    }
}
