-- Indexes for pruning OAuth rows that can no longer matter (Db::prune_oauth, R-3.11.6). Portable
-- SQL for SQLite and Postgres, as 0001.
CREATE INDEX oauth_codes_expires ON oauth_codes (expires_at);
CREATE INDEX oauth_codes_client ON oauth_codes (client_id);
CREATE INDEX oauth_consents_client ON oauth_consents (client_id);
CREATE INDEX agent_tokens_oauth_client ON agent_tokens (oauth_client_id);
