-- Storage per account (R-3.8.21). Portable SQL for SQLite and Postgres, as 0001.
-- The blobs the vault store keeps for each vault, once per vault, with their sizes: a row is
-- written before its blob is stored and goes when GC deletes the blob for good, or with the vault.
-- Derived from the store, so it can always be counted again from it.
CREATE TABLE vault_blobs (
    vault_id TEXT NOT NULL,
    hash TEXT NOT NULL,
    bytes BIGINT NOT NULL,
    PRIMARY KEY (vault_id, hash)
);
-- The vaults made before this accounting: the next GC pass counts their blobs from the store,
-- then takes their row out.
CREATE TABLE storage_uncounted (
    vault_id TEXT PRIMARY KEY
);
INSERT INTO storage_uncounted (vault_id) SELECT id FROM vaults;
