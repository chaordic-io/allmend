-- The server's first account is stored as its operator (R-3.8.23). Until now the role, while no
-- row was stored, went to the oldest account by created_at (seconds), then by id (random), so an
-- account made in the same second as the first could take it over. A server with accounts and no
-- operator stored keeps the one it has now, once; sign-up stores the first account from now on.
-- Portable SQL for SQLite and Postgres, as 0001.
INSERT INTO operators (user_id, since)
SELECT id, created_at FROM users
WHERE NOT EXISTS (SELECT 1 FROM operators)
ORDER BY created_at, id
LIMIT 1;
