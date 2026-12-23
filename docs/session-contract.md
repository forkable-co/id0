# id0 → app session contract

How a 0-suite app accepts identity from id0 instead of running its own login. This
is the contract the reference app (grid0) integrates against; see the suite design
in [0-contrib `docs/platform-identity-and-shell.md`](https://github.com/forkable-co/0-contrib/blob/main/docs/platform-identity-and-shell.md).

## The token

id0 mints an **RS256 JWT** at `POST /v1/session/token` for the current id0 session,
and publishes the public key at `GET /.well-known/jwks.json`. An app validates the
token **statelessly** against that JWKS — it never calls id0 per request.

Claims:

| claim | meaning |
|-------|---------|
| `sub` | user id (uuid) |
| `org` | active org id (uuid) — the app's suite-wide tenant |
| `email`, `name` | profile, for first-sight projection |
| `roles` | suite-level roles in the org (e.g. `["admin"]`) |
| `entitlements` | product keys the org may reach (e.g. `["grid0","word0"]`) |
| `iss` | `id0` (configurable) |
| `aud` | `0-suite` (configurable) |
| `iat`, `exp` | issued-at / expiry (seconds) |

## What an app does

1. **Validate** the token: fetch the JWKS (cache it, keyed by `kid`), verify the
   RS256 signature, and check `iss`, `aud` and `exp`.
2. **Project**: on first sight of a `(sub, org)`, upsert a local `app_user` row
   (id0 `sub` → the app's own user uuid) and map `org` → the app's RLS `tenant_id`.
   Thereafter `require_user` returns the app's existing `CurrentUser { user_id,
   tenant_id }` — **nothing downstream changes**; `zero_tenant`/`zero_authz` and
   every resource table are untouched.
3. **Entitlement gate**: refuse to serve the app if `entitlements` doesn't include
   the app's own product key (defence in depth; the gateway also gates routing).

The app's own `signup`/`login` handlers retire. The only new app-side code is the
token-validation middleware and the `app_user` projection.

## Delivery (Phase 0 vs later)

- **Phase 0:** the gateway obtains the token from id0 and presents it to the app
  (bearer header, or a short-lived cookie on the shared parent domain).
- **Later (full OIDC):** the token arrives via a standard OIDC authorization-code
  flow; the claims and the app-side validation above are unchanged.
