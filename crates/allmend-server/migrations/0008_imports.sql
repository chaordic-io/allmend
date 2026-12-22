-- Imports under way (R-3.8.24). Portable SQL for SQLite and Postgres, as 0001.
-- An import makes its store vault before its account record; this row says so, and is touched
-- while the import makes progress, so a store vault whose import stopped part-way (a restart, a
-- dropped request) is found and purged by GC instead of staying in the store for good.
CREATE TABLE imports (
    vault_id TEXT PRIMARY KEY,
    touched_at BIGINT NOT NULL
);
CREATE INDEX imports_by_touch ON imports (touched_at);
-- The operator is the oldest account (R-3.8.23), asked on every GET /me: without this index that
-- is a scan and a sort of every account on the server.
CREATE INDEX users_by_creation ON users (created_at, id);
