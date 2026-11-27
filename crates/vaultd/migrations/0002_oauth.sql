-- OAuth 2.1 for remote MCP (docs/SPEC.md 3.11). Portable SQL for SQLite and Postgres, as 0001.
-- An access token issued through OAuth is an agent token (agent_tokens) with an expiry and a
-- rotating refresh token; only hashes are stored.

-- Clients registered dynamically (RFC 7591); public clients only (no secret).
CREATE TABLE oauth_clients (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    -- the registered redirect URIs, one per line, matched exactly
    redirect_uris TEXT NOT NULL,
    created_at BIGINT NOT NULL
);

-- A signed-in user looking at the consent page; the ticket is the form's CSRF token.
CREATE TABLE oauth_consents (
    ticket_hash TEXT PRIMARY KEY,
    client_id TEXT NOT NULL REFERENCES oauth_clients (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    redirect_uri TEXT NOT NULL,
    state TEXT,
    code_challenge TEXT NOT NULL,
    scope TEXT NOT NULL,
    expires_at BIGINT NOT NULL
);

-- Authorization codes: single use, short-lived, bound to client, redirect URI and PKCE challenge.
CREATE TABLE oauth_codes (
    code_hash TEXT PRIMARY KEY,
    client_id TEXT NOT NULL REFERENCES oauth_clients (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    redirect_uri TEXT NOT NULL,
    code_challenge TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('editor', 'viewer')),
    -- the consented vaults, space-separated ids
    vault_ids TEXT NOT NULL,
    expires_at BIGINT NOT NULL,
    used_at BIGINT,
    -- the agent token the code was exchanged for (revoked if the code is replayed)
    token_id TEXT
);

ALTER TABLE agent_tokens ADD COLUMN expires_at BIGINT;
ALTER TABLE agent_tokens ADD COLUMN oauth_client_id TEXT REFERENCES oauth_clients (id) ON DELETE CASCADE;
ALTER TABLE agent_tokens ADD COLUMN refresh_hash TEXT;
ALTER TABLE agent_tokens ADD COLUMN refresh_expires_at BIGINT;
ALTER TABLE agent_tokens ADD COLUMN previous_refresh_hash TEXT;
CREATE UNIQUE INDEX agent_tokens_refresh ON agent_tokens (refresh_hash);
CREATE INDEX agent_tokens_previous_refresh ON agent_tokens (previous_refresh_hash);
