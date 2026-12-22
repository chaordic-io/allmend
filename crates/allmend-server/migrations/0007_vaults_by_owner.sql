-- The vaults an account owns, counted for the vault quota (R-3.8.21) on every creation, restore
-- and transfer: without this index the count scans every vault on the server.
-- Portable SQL for SQLite and Postgres, as 0001.
CREATE INDEX vaults_by_owner ON vaults (owner_id) WHERE deleted_at IS NULL;
