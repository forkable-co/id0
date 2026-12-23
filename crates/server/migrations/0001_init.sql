-- id0 identity & org schema with Postgres row-level security (RLS).
--
-- id0 is the suite's identity authority: it owns the canonical users, orgs,
-- memberships and per-org product entitlements. Apps never read these tables —
-- they receive a signed token (see src/token.rs) and keep only a local projection.
--
-- `orgs` here is the suite-wide tenant (an app's per-app `tenant_id` maps onto an
-- `orgs.id`). Membership and entitlement rows are tenant data and carry RLS keyed on
-- the transaction-local `app.tenant_id` (= org id), set per request by
-- `zero_tenant::begin_tenant`; a `app.user_id` self-view (set by `begin_as_user`)
-- lets a user read their own rows at login before an org is chosen. The app connects
-- as a NOSUPERUSER role (db/init/01-app-role.sql) so RLS is never bypassed.

-- A person, suite-wide. `password_hash` is null for a federated (SSO) user.
create table users (
    id            uuid primary key default gen_random_uuid(),
    email         text not null unique,
    display_name  text not null,
    password_hash text,
    created_at    timestamptz not null default now()
);

-- A customer organisation, suite-wide (the shared tenant). `idp` records which
-- identity authority backs it: 'id0' (password here) or a federated connection.
create table orgs (
    id         uuid primary key default gen_random_uuid(),
    slug       text not null unique,
    name       text not null,
    idp        text not null default 'id0',
    created_at timestamptz not null default now()
);

-- Who belongs to an org, and their suite-level role.
create table memberships (
    org_id     uuid not null references orgs (id) on delete cascade,
    user_id    uuid not null references users (id) on delete cascade,
    role       text not null default 'member',
    created_at timestamptz not null default now(),
    primary key (org_id, user_id)
);

-- The products that exist in the suite. Reference data, seeded below; not tenant
-- data, so no RLS.
create table products (
    key  text primary key,
    name text not null
);

-- Which products an org may reach. "Deploy a subset" = the rows here. Tenant data.
create table entitlements (
    org_id      uuid not null references orgs (id) on delete cascade,
    product_key text not null references products (key),
    status      text not null default 'active',   -- 'active' | 'suspended'
    created_at  timestamptz not null default now(),
    primary key (org_id, product_key)
);

-- Enable RLS on the tenant-scoped tables. FORCE also subjects the table owner (the
-- migration/app role) to the policies, so isolation holds even though it owns them.
alter table memberships enable row level security;
alter table memberships force row level security;
alter table entitlements enable row level security;
alter table entitlements force row level security;

-- `nullif(..., '')` makes an unset *or* empty setting resolve to NULL, so the
-- predicate yields zero rows (fail-closed) instead of a cast error.
--
-- memberships: visible within the org's tenant context, OR to the member themselves
-- (the `app.user_id` self-view, set by `begin_as_user`, so login can find a user's
-- orgs before any org is chosen).
create policy memberships_access on memberships
    using (
        org_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        or user_id = nullif(current_setting('app.user_id', true), '')::uuid
    );

-- entitlements: visible only within the org's tenant context.
create policy entitlements_tenant_isolation on entitlements
    using (org_id = nullif(current_setting('app.tenant_id', true), '')::uuid);

-- Seed the known products. Adding a product later is its own migration + a row here.
insert into products (key, name) values
    ('word0', 'word0'),
    ('grid0', 'grid0'),
    ('care0', 'care0'),
    ('plan0', 'plan0'),
    ('type0', 'type0')
on conflict (key) do nothing;
