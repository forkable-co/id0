# id0

The 0 suite's **shared identity & org service**. It owns the canonical users, orgs,
memberships and per-org **product entitlements**, and mints the OIDC-forward token
every app validates to learn who the caller is and which org/products they have — so
a customer running a chosen subset of the suite (say care0 + word0) gets **one
sign-in, one org directory, and a shell to move between products**.

Part of [forkable-co](https://github.com/forkable-co). Suite design:
[0-contrib `docs/platform-identity-and-shell.md`](https://github.com/forkable-co/0-contrib/blob/main/docs/platform-identity-and-shell.md).
App-side contract: [`docs/session-contract.md`](docs/session-contract.md).

## Status

Minimal scaffold (Phase 0): password login over the org directory + a signed
RS256 session token with a published JWKS. Federated SSO (SAML/OIDC in), SCIM, and
an admin console are later phases.

## Stack

Rust backend (`crates/server`: Axum + SQLx + Postgres with Row-Level Security;
`zero-auth`/`zero-tenant`/`zero-http` from 0-libs). Tokens are RS256 JWTs
(`jsonwebtoken`); the public JWK is derived at startup for the JWKS endpoint.

## Run it locally

```sh
docker compose up -d                     # Postgres + the NOSUPERUSER id0_app role
cp .env.example .env
DATABASE_URL=postgres://id0_app:id0_app@127.0.0.1:5432/id0 cargo run -p id0-server
```

Then:

```sh
# create an org + its first user, start a session (saves the cookie)
curl -sc jar -X POST localhost:8099/v1/auth/signup -H 'content-type: application/json' \
  -d '{"email":"a@example.test","display_name":"A","password":"password123","org_name":"Acme"}'

curl -sb jar localhost:8099/v1/auth/me                 # identity + org + entitlements
curl -sb jar -X POST localhost:8099/v1/session/token   # the JWT an app validates
curl -s  localhost:8099/.well-known/jwks.json          # the key to validate it with
```

## Endpoints

| Method | Path | Purpose |
|--------|------|---------|
| POST | `/v1/auth/signup` | create an org + first (admin) user; seed entitlements; start a session |
| POST | `/v1/auth/login` | email + password → session |
| POST | `/v1/auth/logout` | clear the session |
| GET  | `/v1/auth/me` | current identity, org, role, entitlements |
| POST | `/v1/session/token` | mint the signed token apps validate |
| GET  | `/.well-known/jwks.json` | the public key for token validation |

## Commands

- `cargo clippy --all-targets -- -D warnings` · `cargo test` · `cargo test -- --ignored`
  (DB-backed tests, against a Postgres service — `docker compose up -d`).

MPL-2.0.
