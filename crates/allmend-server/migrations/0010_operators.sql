-- The server's operators (R-3.8.23). Portable SQL for SQLite and Postgres, as 0001.
-- The role lives only here, never in a vault file or the config file. While no row is stored,
-- the first account (the oldest by created_at, then by id) is the operator.
CREATE TABLE operators (
    user_id TEXT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    since BIGINT NOT NULL
);
-- The server's own settings: one row, which a change of the operators locks first, so two
-- operators giving the role up at once can't leave the server without one.
CREATE TABLE server_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    operators_changed_at BIGINT
);
INSERT INTO server_settings (id) VALUES (1);
