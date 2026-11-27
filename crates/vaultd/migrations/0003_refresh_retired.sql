-- Every refresh token an OAuth agent token has retired, so presenting any of them again (not
-- only the one replaced last) is detected as reuse and revokes the token (R-3.11.6, OAuth 2.1
-- §4.3.1). Portable SQL for SQLite and Postgres, as 0001. Only hashes are stored.
CREATE TABLE oauth_refresh_retired (
    hash TEXT PRIMARY KEY,
    token_id TEXT NOT NULL REFERENCES agent_tokens (id) ON DELETE CASCADE
);
CREATE INDEX oauth_refresh_retired_token ON oauth_refresh_retired (token_id);
