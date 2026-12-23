//! Process configuration, entirely from the environment (12-factor; Docker-friendly).

/// Server configuration.
pub struct Config {
    /// Postgres connection string. MUST point at the NOSUPERUSER app role so RLS
    /// is enforced (a superuser connection silently bypasses row-level security).
    pub database_url: String,
    /// Address to bind the HTTP server to.
    pub bind_addr: String,
    /// Postgres connection-pool size.
    pub max_connections: u32,
    /// Mark the session cookie `Secure` (set in production behind HTTPS).
    pub secure_cookies: bool,
    /// Token issuance (JWT / JWKS) settings.
    pub jwt: JwtConfig,
}

/// Settings for the signed session token id0 issues and apps validate.
pub struct JwtConfig {
    /// RSA private key (PKCS#8 PEM) to sign tokens with. When unset, id0 generates
    /// an ephemeral dev key at startup and logs a warning — fine for local dev, but
    /// tokens won't survive a restart or span replicas, so set this in production.
    pub private_key_pem: Option<String>,
    /// The `iss` claim and JWKS issuer identity.
    pub issuer: String,
    /// The `aud` claim — the audience apps check for (the suite).
    pub audience: String,
    /// Token lifetime in seconds.
    pub ttl_secs: u64,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            database_url: std::env::var("DATABASE_URL")
                .map_err(|_| anyhow::anyhow!("DATABASE_URL must be set"))?,
            bind_addr: std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8099".to_string()),
            max_connections: std::env::var("MAX_CONNECTIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(5),
            secure_cookies: std::env::var("SECURE_COOKIES")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false),
            jwt: JwtConfig {
                private_key_pem: std::env::var("ID0_JWT_PRIVATE_KEY_PEM").ok(),
                issuer: std::env::var("ID0_ISSUER").unwrap_or_else(|_| "id0".to_string()),
                audience: std::env::var("ID0_AUDIENCE").unwrap_or_else(|_| "0-suite".to_string()),
                ttl_secs: std::env::var("ID0_TOKEN_TTL_SECS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(900),
            },
        })
    }
}
