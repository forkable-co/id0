<p align="center">
  <img src=".github/banner.svg" alt="id0 — identity-api" width="100%">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/identity--api-6366f1?style=flat-square&labelColor=6366f1" alt="identity-api">&nbsp;
  <img src="https://img.shields.io/badge/license-MPL--2.0-2563eb?style=flat-square" alt="MPL-2.0">&nbsp;
  <img src="https://img.shields.io/badge/deploy-self--hosted-16a34a?style=flat-square" alt="self-hosted">&nbsp;
  <img src="https://img.shields.io/badge/stack-Rust-475569?style=flat-square" alt="Rust">&nbsp;
  <a href="https://github.com/forkable-co/suite"><img src="https://img.shields.io/badge/%E2%AC%A2%20forkable%20suite-6366f1?style=flat-square&labelColor=0b1020" alt="part of the forkable suite"></a>
</p>

The 0 suite's **identity-api** — a thin service over [Keycloak](https://www.keycloak.org/)'s
admin REST API. Keycloak is the identity engine (users, credentials, login, the
account/admin consoles, **Organizations**, IdP brokering/SCIM); id0 exposes the
suite-shaped operations the admin console needs and owns per-org **product
entitlements**. So a customer running a chosen subset of the suite (say care0 +
word0) gets one sign-in, one org directory, and a shell to move between products.

id0 holds **no identity data of its own** — orgs, users and entitlements live in
Keycloak (entitlements as an Organization attribute). It is stateless and scales
freely.

Part of [forkable-co](https://github.com/forkable-co). Suite design:
[0-contrib `docs/identity-architecture.md`](https://github.com/forkable-co/0-contrib/blob/main/docs/identity-architecture.md).
The token the apps validate: [`docs/token-contract.md`](docs/token-contract.md).

## Stack

Rust backend (`crates/server`: Axum; `reqwest` to Keycloak's admin REST API;
`jsonwebtoken` to validate the caller's Keycloak token against the realm JWKS;
`zero-http` from 0-libs for the shared error contract). No database.

## Keycloak client it needs

id0 authenticates to Keycloak as a confidential **service-account** client
(`client_credentials`). That client must have:

- `serviceAccountsEnabled`, and the service account granted the `realm-management`
  role **`realm-admin`**;
- the **`kc-admin-api`** client scope as a default scope — **required by Keycloak
  26.x**; without it the admin REST API returns 401 even with full realm-admin
  roles (it supplies the admin-resource audience + scope the API checks).

The suite realm template provisions this client; see the umbrella / the suite
`keycloak/` for realm-as-code.

## Run it locally

```sh
docker compose up -d        # a Keycloak with the suite realm imported (:8080)
# provision the admin client + a suite-admin caller (see RELEASING.md), then:
KEYCLOAK_URL=http://127.0.0.1:8080 KEYCLOAK_REALM=forkable \
  KEYCLOAK_ADMIN_CLIENT_ID=id0-admin KEYCLOAK_ADMIN_CLIENT_SECRET=... \
  cargo run -p id0-server
```

## Endpoints

Every `/v1` route requires a caller token from the realm carrying the admin realm
role (`ID0_ADMIN_ROLE`, default `suite-admin`). `/health` is open.

| Method | Path | Purpose |
|--------|------|---------|
| GET  | `/health` | liveness |
| GET  | `/v1/orgs` | list organizations (with entitlements) |
| POST | `/v1/orgs` | create an organization `{name, entitlements[]}` |
| GET  | `/v1/orgs/{id}` | get one organization |
| PUT  | `/v1/orgs/{id}/entitlements` | set the org's product entitlements |
| GET  | `/v1/orgs/{id}/members` | list members |
| POST | `/v1/orgs/{id}/members` | create a user and add them `{email, name?}` |

## Configuration (environment)

| Var | Required | Meaning |
|-----|----------|---------|
| `KEYCLOAK_URL` | yes | Keycloak base URL, no trailing slash |
| `KEYCLOAK_REALM` | yes | the realm id0 administers |
| `KEYCLOAK_ADMIN_CLIENT_ID` | yes | the service-account client |
| `KEYCLOAK_ADMIN_CLIENT_SECRET` | yes | its secret |
| `ID0_ADMIN_ROLE` | no (`suite-admin`) | realm role a caller must hold |
| `BIND_ADDR` | no (`127.0.0.1:8099`) | listen address |

## Commands

- `cargo clippy --all-targets -- -D warnings` · `cargo build -p id0-server`

MPL-2.0.

## Part of the forkable suite

`id0` is one piece of the **[forkable suite](https://github.com/forkable-co/suite)** — a self-hostable alternative to Microsoft&nbsp;365 / Google&nbsp;Workspace, built for NGOs and the social sector. One sign-in (Keycloak), one content plane (file0), your server.

[suite](https://github.com/forkable-co/suite) · [gateway](https://github.com/forkable-co/gateway) · [file0](https://github.com/forkable-co/file0) · [word0](https://github.com/forkable-co/word0) · [grid0](https://github.com/forkable-co/grid0) · [pdf0](https://github.com/forkable-co/pdf0) · [plan0](https://github.com/forkable-co/plan0) · [type0](https://github.com/forkable-co/type0)
