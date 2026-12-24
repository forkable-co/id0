# Releasing id0

id0 ships **versioned releases** with a published Docker image and Helm chart.

## Versioning

id0 uses semver `vMAJOR.MINOR.PATCH` on **its own line** — unlike grid0/word0 it
embeds no engine, so nothing external pins its minor. Bump `PATCH` for fixes,
`MINOR` for backward-compatible features (new endpoints, claims), `MAJOR` for a
breaking change to the token contract apps depend on (`docs/token-contract.md`).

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
  --set keycloak.url=http://keycloak:8080 \
  --set keycloak.realm=forkable \
  --set keycloak.adminClientSecret=<the id0-admin client secret>
```

id0 is **stateless** — no database. It administers the Keycloak realm named above as
the `keycloak.adminClientId` client (default `id0-admin`), which the suite realm
template provisions with a service account holding `realm-admin` **and** the
`kc-admin-api` client scope (Keycloak 26.x needs the scope, or the admin API 401s).
Set `keycloak.adminClientSecret` to that client's secret (a secret — keep it out of
version control). Being stateless, id0 scales to any `replicaCount`.

In the suite umbrella, `keycloak.url` points at the bundled Keycloak and the secret
is wired from the shared secret.

## Not yet

- Multi-arch images (amd64 only today).
- A suite admin UI over these endpoints; invite emails; per-org IdP brokering/SCIM
  configuration — later phases.
