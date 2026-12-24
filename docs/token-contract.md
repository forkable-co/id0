# Suite token contract

How a 0-suite app accepts identity without running its own login. **Keycloak** issues
the token (id0 does not — id0 only administers Keycloak and entitlements). The apps
validate it statelessly against the realm's JWKS. This is the contract the reference
app (grid0) integrates against; suite design in
[0-contrib `docs/identity-architecture.md`](https://github.com/forkable-co/0-contrib/blob/main/docs/identity-architecture.md).

## The token

Keycloak mints an **RS256 access token** through a standard OIDC flow and publishes
its keys at `GET /realms/{realm}/protocol/openid-connect/certs`. An app validates the
token against that JWKS — it never calls id0 or Keycloak per request.

Protocol mappers on the suite client put these claims in the token:

| claim | meaning |
|-------|---------|
| `sub` | user id (uuid) |
| `org` | the caller's org id (uuid) — the app's suite-wide tenant |
| `email`, `name` | profile, for first-sight projection |
| `entitlements` | product keys the org may reach (e.g. `["grid0","word0"]`) |
| `iss` | `{keycloak}/realms/{realm}` |
| `aud` | `0-suite` (the audience the apps check) |
| `iat`, `exp` | issued-at / expiry (seconds) |

`org`/`entitlements` are currently sourced from user attributes; the production shape
sources `org` from the user's Keycloak **Organization** membership and `entitlements`
from an **Organization attribute** (per-org, set once by id0) — the claim names are
unchanged, so it is mapper config, not an app change.

## What an app does

1. **Validate**: fetch the realm JWKS (cache by `kid`), verify the RS256 signature,
   check `iss`, `aud` and `exp`.
2. **Project**: on first sight of a `(sub, org)`, upsert a local user row
   (`sub` → the app's own user uuid) and map `org` → the app's RLS `tenant_id`.
   Thereafter `require_user` returns the app's existing `CurrentUser { user_id,
   tenant_id }` — nothing downstream changes; `zero_tenant`/`zero_authz` and every
   resource table are untouched.
3. **Entitlement gate**: refuse to serve the app if `entitlements` doesn't include
   the app's own product key (defence in depth; the gateway also gates routing).

The app's own `signup`/`login` handlers retire. The only app-side code is the
token-validation middleware and the user projection. (grid0 proved this: pointed at
a Keycloak realm's JWKS/issuer, it accepted a Keycloak token with no code change.)

## Delivery

- The gateway runs the OIDC flow against Keycloak and presents the token to the app
  (via each app's `/enter?token=`, or a short-lived cookie on the shared parent
  domain). The claims and app-side validation above are the same regardless.
