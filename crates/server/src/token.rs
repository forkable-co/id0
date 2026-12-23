//! The signed session token id0 issues and apps validate.
//!
//! An app never calls id0 to authorize a request. id0 mints an **RS256 JWT**
//! carrying the identity claims (who, which org, which products the org may reach),
//! and apps validate it statelessly against the **JWKS** this service publishes at
//! `/.well-known/jwks.json`. This is OIDC-forward: the same claims grow into a full
//! OIDC provider later without changing the app side.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use rsa::RsaPublicKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding};
use rsa::traits::PublicKeyParts;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

/// The one signing key's id, surfaced in the JWT header and the JWKS so a validator
/// picks the right key. A single key is enough for now; rotation adds more.
const KID: &str = "id0-1";

/// The claims an id0 token carries — the app-facing contract. An app reads `sub`
/// (user), `org` (active org → its local tenant), and `entitlements` (product keys)
/// and keeps only a projection; it never queries id0's tables.
#[derive(Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub org: String,
    pub email: String,
    pub name: String,
    pub roles: Vec<String>,
    pub entitlements: Vec<String>,
    pub iss: String,
    pub aud: String,
    pub iat: u64,
    pub exp: u64,
}

/// Everything needed to mint one token, resolved from the session + DB by the caller.
pub struct TokenInput {
    pub user_id: Uuid,
    pub org_id: Uuid,
    pub email: String,
    pub name: String,
    pub roles: Vec<String>,
    pub entitlements: Vec<String>,
}

/// Signs tokens and publishes the matching JWKS. Held behind an `Arc` in the app
/// state (it is not cheap to clone, and never changes after startup).
pub struct Signer {
    encoding: EncodingKey,
    jwks: Value,
    issuer: String,
    audience: String,
    ttl_secs: u64,
}

impl Signer {
    /// Build from the configured private key, or generate an ephemeral dev key when
    /// none is set (the caller logs the warning). Derives the public JWK from the key.
    pub fn new(
        private_key_pem: Option<&str>,
        issuer: String,
        audience: String,
        ttl_secs: u64,
    ) -> anyhow::Result<Self> {
        let private = match private_key_pem {
            Some(pem) => rsa::RsaPrivateKey::from_pkcs8_pem(pem)
                .map_err(|e| anyhow::anyhow!("ID0_JWT_PRIVATE_KEY_PEM is not a PKCS#8 RSA key: {e}"))?,
            None => rsa::RsaPrivateKey::new(&mut rand::thread_rng(), 2048)
                .map_err(|e| anyhow::anyhow!("generating a dev RSA key: {e}"))?,
        };
        let pem = private
            .to_pkcs8_pem(LineEnding::LF)
            .map_err(|e| anyhow::anyhow!("encoding the signing key: {e}"))?;
        let encoding = EncodingKey::from_rsa_pem(pem.as_bytes())
            .map_err(|e| anyhow::anyhow!("loading the signing key: {e}"))?;

        let public = RsaPublicKey::from(&private);
        let n = URL_SAFE_NO_PAD.encode(public.n().to_bytes_be());
        let e = URL_SAFE_NO_PAD.encode(public.e().to_bytes_be());
        let jwks = json!({
            "keys": [{
                "kty": "RSA", "use": "sig", "alg": "RS256", "kid": KID, "n": n, "e": e
            }]
        });

        Ok(Self { encoding, jwks, issuer, audience, ttl_secs })
    }

    /// The public JWKS document to publish at `/.well-known/jwks.json`.
    pub fn jwks(&self) -> Value {
        self.jwks.clone()
    }

    /// Mint a signed token for `input`.
    pub fn sign(&self, input: TokenInput) -> anyhow::Result<String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| anyhow::anyhow!("clock before epoch: {e}"))?
            .as_secs();
        let claims = Claims {
            sub: input.user_id.to_string(),
            org: input.org_id.to_string(),
            email: input.email,
            name: input.name,
            roles: input.roles,
            entitlements: input.entitlements,
            iss: self.issuer.clone(),
            aud: self.audience.clone(),
            iat: now,
            exp: now + self.ttl_secs,
        };
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(KID.to_string());
        jsonwebtoken::encode(&header, &claims, &self.encoding)
            .map_err(|e| anyhow::anyhow!("signing token: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{Algorithm, DecodingKey, Validation};

    // A token signed by a freshly-generated key validates against that key's JWKS,
    // and carries the identity + entitlement claims an app reads. No DB needed.
    #[test]
    fn mints_a_token_an_app_can_validate_from_the_jwks() {
        let signer =
            Signer::new(None, "id0".into(), "0-suite".into(), 900).expect("signer");
        let org = Uuid::new_v4();
        let user = Uuid::new_v4();
        let jwt = signer
            .sign(TokenInput {
                user_id: user,
                org_id: org,
                email: "a@example.test".into(),
                name: "A".into(),
                roles: vec!["admin".into()],
                entitlements: vec!["grid0".into(), "word0".into()],
            })
            .expect("sign");

        // Reconstruct the decoding key from the published JWKS, exactly as an app would.
        let jwks = signer.jwks();
        let key = &jwks["keys"][0];
        let decoding = DecodingKey::from_rsa_components(
            key["n"].as_str().unwrap(),
            key["e"].as_str().unwrap(),
        )
        .expect("decoding key from jwks");

        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&["0-suite"]);
        validation.set_issuer(&["id0"]);
        let data = jsonwebtoken::decode::<Claims>(&jwt, &decoding, &validation)
            .expect("token validates against the jwks");

        assert_eq!(data.claims.sub, user.to_string());
        assert_eq!(data.claims.org, org.to_string());
        assert_eq!(data.claims.entitlements, vec!["grid0", "word0"]);
    }

    // A token signed by one key must NOT validate against a different key's JWKS.
    #[test]
    fn a_foreign_key_does_not_validate() {
        let a = Signer::new(None, "id0".into(), "0-suite".into(), 900).unwrap();
        let b = Signer::new(None, "id0".into(), "0-suite".into(), 900).unwrap();
        let jwt = a
            .sign(TokenInput {
                user_id: Uuid::new_v4(),
                org_id: Uuid::new_v4(),
                email: "a@example.test".into(),
                name: "A".into(),
                roles: vec![],
                entitlements: vec![],
            })
            .unwrap();
        let bk = b.jwks();
        let decoding = DecodingKey::from_rsa_components(
            bk["keys"][0]["n"].as_str().unwrap(),
            bk["keys"][0]["e"].as_str().unwrap(),
        )
        .unwrap();
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&["0-suite"]);
        validation.set_issuer(&["id0"]);
        assert!(jsonwebtoken::decode::<Claims>(&jwt, &decoding, &validation).is_err());
    }
}
