-- What a replica must not keep to itself (docs/proposals/app-sync.md §3.18, R-3.8.10, R-3.13.9).
-- Portable SQL for SQLite and Postgres, as 0001.

-- Rate-limit buckets shared by every replica (R-3.8.10; used on Postgres only, SQLite keeps them
-- in its one process). A bucket per kind of request and key; the key is stored only as its
-- SHA-256 (hex), as it can be an email or a client address. `tokens` as of `updated_ms` (unix
-- milliseconds); `taken` says whether the last request took one (1) or was refused (0).
CREATE TABLE rate_limits (
    kind TEXT NOT NULL,
    key_hash TEXT NOT NULL,
    tokens DOUBLE PRECISION NOT NULL,
    updated_ms BIGINT NOT NULL,
    taken BIGINT NOT NULL,
    PRIMARY KEY (kind, key_hash)
);
-- The buckets that have filled up again, for pruning.
CREATE INDEX rate_limits_updated ON rate_limits (kind, updated_ms);

-- Remote MCP sessions (R-3.13.9): what any replica needs to take a session over, by the SHA-256
-- (hex) of its `Mcp-Session-Id`: the client's `initialize` parameters (JSON) and the model stated
-- with `set_model` in it (R-3.3.112). Unix seconds.
CREATE TABLE mcp_sessions (
    id_hash TEXT PRIMARY KEY,
    init TEXT NOT NULL,
    model TEXT,
    created_at BIGINT NOT NULL,
    used_at BIGINT NOT NULL
);
CREATE INDEX mcp_sessions_used ON mcp_sessions (used_at);

-- The model each agent token stated without an MCP session (R-3.3.112).
CREATE TABLE mcp_models (
    token_id TEXT PRIMARY KEY REFERENCES agent_tokens (id) ON DELETE CASCADE,
    model TEXT NOT NULL
);

-- Secrets every replica shares (hex), made once by whichever replica needs one first: the key
-- MCP claim instances are derived with (R-3.13.8).
CREATE TABLE server_secrets (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- The files under `.allmend/local/` of the server's copy of each vault (R-3.13.2, R-3.13.9): the
-- history of remote MCP writes (who changed what, the versions behind undo, claim notes) and the
-- sessions' caches, shared by every replica as one computer's processes share a folder. `data`
-- is the file's bytes (BYTEA on Postgres; a blob on SQLite); `written_ms` (unix milliseconds)
-- orders the history versions for dropping the oldest past their bound.
CREATE TABLE vault_local_files (
    vault_id TEXT NOT NULL REFERENCES vaults (id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    data BYTEA NOT NULL,
    written_ms BIGINT NOT NULL,
    PRIMARY KEY (vault_id, path)
);
