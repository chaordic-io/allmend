# Self-hosting mimirbased

`mimirbased` is the sync server (docs/spec/05-server.md). The minimal setup is this directory's compose
file: `mimirbased` with its SQLite account database on a volume, and SeaweedFS as the S3-compatible
vault store. All vault content (blobs, the change log, snapshots) lives in the store; only the
account database (users, devices, tokens, memberships) is local to `mimirbased`.

## Run it

You need Docker with the compose plugin (Podman's Docker API works too).

```sh
cp deploy/.env.example deploy/.env        # set S3_ACCESS_KEY, S3_SECRET_KEY, MIMIRBASED_PUBLIC_URL
make image                                # builds mimirbased:local from deploy/mimirbased/Dockerfile
docker compose -f deploy/compose.yml --env-file deploy/.env up -d
curl -fsS http://localhost:8080/readyz    # {"status":"ready"}
```

`make image` sends only the files git knows about as the build context. Plain
`docker build -f deploy/mimirbased/Dockerfile .` also works from a clean checkout (no `target/`).

The first account to sign up is the only one allowed (`MIMIRBASED_SIGNUP=first-user`). Set it to `open`
for a server others sign up to. SeaweedFS's ports are not published; only `mimirbased` is, on
`MIMIRBASED_PORT` of the host's loopback address (`MIMIRBASED_BIND=127.0.0.1`), so only a reverse proxy
on the same host reaches it. Set `MIMIRBASED_BIND=0.0.0.0` only when no reverse proxy runs on this
host; never together with `trust_forwarded_for`.

Put `mimirbased` behind a reverse proxy that terminates TLS (Caddy, nginx, Traefik). Set
`MIMIRBASED_PUBLIC_URL` to the public `https://` URL. If the proxy sets `X-Forwarded-For`, set
`trust_forwarded_for = true` under `[proxy]` (edit the `mimirbased_toml` config in `compose.yml`).

Probes: `GET /healthz` (the process runs) and `GET /readyz` (the account database answers). The
compose file uses `/readyz` as the health check. The image also declares a `HEALTHCHECK` on
`/healthz` (port 8080), which Docker keeps but Podman drops from OCI images.

## Configuration

The compose file writes `/etc/mimirbased/mimirbased.toml` from `deploy/.env`. For other setups (a
different store, Postgres, telemetry, limits) start from `deploy/mimirbased.toml`. Every key is
documented in `crates/mimirbased/src/config.rs`, and unknown keys are refused.

## The vault store

- **Any S3-compatible store** works if it supports create-only writes (`If-None-Match: *`). At
  start, `mimirbased` runs the **conditional-write probe**: it writes a probe key twice with a
  create-only write and requires the second write to be refused. If the store ignores the
  condition, `mimirbased` refuses to start, because revisions could then be overwritten silently.
  SeaweedFS passes (the smoke test runs against it). AWS S3 has supported create-only writes since
  2024. For any other store, start `mimirbased` against it and see whether it passes.
- **Turn on bucket versioning**, where the store supports it, so an accidental delete or overwrite
  outside `mimirbased` can be undone. Add a lifecycle rule that expires old non-current versions
  after your recovery window.
- **Turn on server-side encryption** (SSE-S3 or SSE-KMS) for data at rest.
- Give `mimirbased` its own credentials with access to its bucket (or its prefix) only.
- `mimirbased verify <vault-id>` checks one vault in the store: every blob exists and matches its
  hash, the log has no gaps, and it replays. It prints a JSON report and exits 1 on problems:

  ```sh
  docker compose -f deploy/compose.yml exec mimirbased /usr/local/bin/mimirbased verify <vault-id>
  ```

## Backups

- **The account database** (`/var/lib/mimirbased/accounts.db` on the `mimirbased-data` volume) holds
  every account, device, token and membership. Back it up regularly. SQLite must not be copied
  while it is being written, so stop `mimirbased` for the copy (it takes seconds):

  ```sh
  docker compose -f deploy/compose.yml stop mimirbased
  docker run --rm -v mimirbased_mimirbased-data:/data -v "$PWD":/backup docker.io/library/busybox:1.37.0-musl \
    cp /data/accounts.db /backup/accounts-$(date +%F).db
  docker compose -f deploy/compose.yml start mimirbased
  ```

  With Postgres (`[storage.accounts] kind = "postgres"`), use `pg_dump` or your provider's
  backups instead.
- **The vault store** holds the vaults themselves. With SeaweedFS in this compose file, back up
  the `seaweedfs-data` volume, or replicate the bucket to another store. With a hosted S3,
  versioning plus cross-region replication is the usual choice.
- History is kept in the store: every change for 30 days, then daily snapshots
  (`[gc] retention_days`).
- A deleted vault is kept, restorable by its account owner (`POST /vaults/{id}/restore`), for 30
  days; then GC purges its data from the store and its record from the account database
  (`[gc] deleted_vault_days`). Backups taken before the purge still hold it.

## Upgrading

Rebuild the image (`make image`) and run `docker compose … up -d`. `mimirbased` applies pending
account-database migrations at start. Back up the account database first.

## Smoke test

`make smoke` builds the image and starts this compose file under a unique project name. It runs
the critical path through the HTTP API: sign up, device login, create a vault, push a change
with a blob, pull it, a second device sees it, an agent token scoped to another vault is refused,
then `mimirbased verify`. It then removes everything (`deploy/smoke.sh`).
