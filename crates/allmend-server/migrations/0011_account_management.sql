-- What an operator manages on the Server page (R-3.8.23). Portable SQL for SQLite and Postgres,
-- as 0001.
-- When an operator disabled the account: until it is enabled again (NULL) it can't sign in, and
-- its device tokens, sessions and agent tokens are refused. Nothing of it is removed.
ALTER TABLE users ADD COLUMN disabled_at BIGINT;
-- Who may sign up, as an operator set it ('open' or 'first-user'); NULL: the config file's
-- `[signup] mode`. A mode set back to the config file's is stored as NULL again.
ALTER TABLE server_settings ADD COLUMN signup_mode TEXT CHECK (signup_mode IN ('open', 'first-user'));
