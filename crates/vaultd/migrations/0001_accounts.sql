-- The account database (docs/spec/05-server.md "Storage", docs/SPEC.md 3.8).
-- One set of migrations for SQLite and Postgres: portable SQL only (TEXT, BIGINT, CHECK, partial
-- unique indexes, ON DELETE CASCADE). Timestamps are unix seconds. Ids are 32 hex characters.
-- Tokens are stored only as SHA-256 hashes (hex).

CREATE TABLE users (
    id TEXT PRIMARY KEY,
    -- normalised: trimmed, NFC, lowercase (R-3.8.1)
    email TEXT NOT NULL UNIQUE,
    -- Argon2id PHC string (R-3.8.3)
    password_hash TEXT NOT NULL,
    created_at BIGINT NOT NULL
);

-- One-off claims on the whole instance; 'first-user' makes the first sign-up race-free (R-3.8.2).
CREATE TABLE instance_claims (
    name TEXT PRIMARY KEY,
    claimed_at BIGINT NOT NULL
);

CREATE TABLE vaults (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    -- the account the vault belongs to (tenancy, docs/spec/05-server.md "Deployment")
    owner_id TEXT NOT NULL REFERENCES users (id),
    created_at BIGINT NOT NULL,
    -- also written first in every membership transaction, to serialise them per vault
    updated_at BIGINT NOT NULL,
    -- soft delete (R-3.8.12): the row stays until the vault store's data is purged
    deleted_at BIGINT
);

CREATE TABLE memberships (
    vault_id TEXT NOT NULL REFERENCES vaults (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('owner', 'editor', 'viewer')),
    handle TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY (vault_id, user_id),
    UNIQUE (vault_id, handle)
);
CREATE INDEX memberships_by_user ON memberships (user_id);

CREATE TABLE device_tokens (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    created_at BIGINT NOT NULL,
    last_used_at BIGINT,
    revoked_at BIGINT
);
CREATE INDEX device_tokens_by_user ON device_tokens (user_id);

CREATE TABLE agent_tokens (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('editor', 'viewer')),
    token_hash TEXT NOT NULL UNIQUE,
    created_by TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at BIGINT NOT NULL,
    last_used_at BIGINT,
    revoked_at BIGINT
);
-- a user's active tokens have distinct names (the name is the actor in history)
CREATE UNIQUE INDEX agent_tokens_active_name ON agent_tokens (created_by, name) WHERE revoked_at IS NULL;

CREATE TABLE agent_token_vaults (
    token_id TEXT NOT NULL REFERENCES agent_tokens (id) ON DELETE CASCADE,
    vault_id TEXT NOT NULL REFERENCES vaults (id) ON DELETE CASCADE,
    PRIMARY KEY (token_id, vault_id)
);
CREATE INDEX agent_token_vaults_by_vault ON agent_token_vaults (vault_id);

CREATE TABLE invites (
    id TEXT PRIMARY KEY,
    vault_id TEXT NOT NULL REFERENCES vaults (id) ON DELETE CASCADE,
    email TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('editor', 'viewer')),
    token_hash TEXT NOT NULL UNIQUE,
    created_by TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    accepted_at BIGINT,
    accepted_by TEXT REFERENCES users (id) ON DELETE SET NULL,
    revoked_at BIGINT
);
-- at most one open invite per vault and address
CREATE UNIQUE INDEX invites_open ON invites (vault_id, email) WHERE accepted_at IS NULL AND revoked_at IS NULL;
