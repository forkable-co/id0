# Releasing id0

id0 ships **versioned releases** with a published Docker image and Helm chart.

## Versioning

id0 uses semver `vMAJOR.MINOR.PATCH` on **its own line** — unlike grid0/word0 it
embeds no engine, so nothing external pins its minor. Bump `PATCH` for fixes,
`MINOR` for backward-compatible features (new endpoints, claims), `MAJOR` for a
breaking change to the token/session contract apps depend on
(`docs/session-contract.md`).

## Cutting a release (maintainers)

Releasing/tagging is irreversible — do it deliberately, from green `main`.

1. Ensure `main` is green.
2. Tag and push:
   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```
3. The `release` workflow then:
   - builds and pushes the image `ghcr.io/forkable-co/id0:0.1.0` (+ `:latest`);
   - packages and pushes the Helm chart to `oci://ghcr.io/forkable-co/charts/id0`
     at the same version;
   - creates the GitHub release with auto-generated notes and the chart `.tgz`.

A PR that changes the `Dockerfile` or `charts/` builds the image (without pushing)
and lints/packages the chart, so packaging breakage is caught before a tag.

## Deploying a release

```bash
helm install id0 oci://ghcr.io/forkable-co/charts/id0 --version 0.1.0 \
  --set postgresql.superuserPassword=<pick-one> \
  --set postgresql.appPassword=<pick-one> \
  --set-file jwt.privateKey=id0-signing-key.pem
# production: use a managed DB instead of the bundled Postgres —
#   --set postgresql.enabled=false --set externalDatabase.url=postgres://id0_app:...@host/id0
```

Generate the signing key once with
`openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 > id0-signing-key.pem`.
It is a **secret** — keep it out of version control; apps validate tokens against
the matching public key id0 publishes at `/.well-known/jwks.json`.

The bundled Postgres creates a **NOSUPERUSER** `id0_app` role that id0 connects as,
so RLS (tenant isolation) is enforced; an external DB URL must likewise point at a
NOSUPERUSER role.

With `jwt.privateKey` set, id0 can run **more than one replica** (sessions are in
Postgres and signing is stateless). Without it, id0 signs with an ephemeral per-pod
key — keep `replicaCount: 1` and expect tokens to reset on restart.

## Not yet

- Multi-arch images (amd64 only today).
- Federated SSO (SAML/OIDC in), SCIM, admin console — later phases.
