-- The purge of deleted vaults (R-3.8.12). Portable SQL for SQLite and Postgres, as 0001.
-- When the purge of a deleted vault's store data began: from then on it can no longer be
-- restored, so a restore never races a purge.
ALTER TABLE vaults ADD COLUMN purge_started_at BIGINT;
-- The deleted vaults, for finding the ones due for the purge.
CREATE INDEX vaults_deleted ON vaults (deleted_at) WHERE deleted_at IS NOT NULL;
