-- Per-account login lockout (zero_auth::lockout). Keyed by the presented
-- identifier (lower-cased email), so it is deliberately NOT tenant-scoped and
-- carries no RLS — it is consulted before a user is resolved to an org. This DDL
-- is zero_auth::lockout::MIGRATION_SQL.
--
-- Missing in 0001: login (`POST /v1/auth/login`) calls the lockout check, which
-- fails without this table. Signup/token don't touch it, so the gap only surfaces
-- on a password login.
create table if not exists login_attempts (
    account      text primary key,
    failures     integer not null default 0,
    locked_until timestamptz,
    updated_at   timestamptz not null default now()
);
