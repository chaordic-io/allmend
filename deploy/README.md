# Self-hosting allmend-server

`allmend-server` is the sync server (docs/spec/05-server.md). The minimal setup is this directory's compose
file: `allmend-server` with its SQLite account database on a volume, and SeaweedFS as the S3-compatible
vault store. All vault content (blobs, the change log, snapshots) lives in the store; only the
account database (users, devices, tokens, memberships) is local to `allmend-server`.

## Run it

You need Docker with the compose plugin (Podman's Docker API works too).

```sh
cp deploy/.env.example deploy/.env        # set S3_ACCESS_KEY, S3_SECRET_KEY, ALLMEND_SERVER_PUBLIC_URL
make image                                # builds allmend-server:local from deploy/allmend-server/Dockerfile
docker compose -f deploy/compose.yml --env-file deploy/.env up -d
curl -fsS http://localhost:8080/readyz    # {"status":"ready"}
```

`make image` sends only the files git knows about as the build context. Plain
`docker build -f deploy/allmend-server/Dockerfile .` also works from a clean checkout (no `target/`).

The first account to sign up is the only one allowed (`ALLMEND_SERVER_SIGNUP=first-user`). Set it to `open`
for a server others sign up to. SeaweedFS's ports are not published; only `allmend-server` is, on
`ALLMEND_SERVER_PORT` of the host's loopback address (`ALLMEND_SERVER_BIND=127.0.0.1`), so only a reverse proxy
on the same host reaches it. Set `ALLMEND_SERVER_BIND=0.0.0.0` only when no reverse proxy runs on this
host; never together with `trust_forwarded_for`.

Put `allmend-server` behind a reverse proxy that terminates TLS (Caddy, nginx, Traefik). Set
`ALLMEND_SERVER_PUBLIC_URL` to the public `https://` URL. If the proxy sets `X-Forwarded-For`, set
`trust_forwarded_for = true` under `[proxy]` (edit the `allmend_server_toml` config in `compose.yml`).

For a server at home that only your own devices reach, with HTTPS through Tailscale's certificate
instead of a reverse proxy of your own, see
[A home server on Tailscale](../docs/guides/home-server-on-tailscale.md).

Probes: `GET /healthz` (the process runs) and `GET /readyz` (the account database answers). The
compose file uses `/readyz` as the health check. The image also declares a `HEALTHCHECK` on
`/healthz` (port 8080), which Docker keeps but Podman drops from OCI images.

## The web app

The image carries the web app, and the compose file serves it at `/` (`[web] dir` in its config):
open `ALLMEND_SERVER_PUBLIC_URL` in a browser to sign in and use your vaults there. A web app
syncs only with the server that serves it. Reach it through the TLS reverse proxy: its sign-in is
a `Secure` cookie, which Safari (WebKit) does not keep over plain `http://`, not even from
`localhost`, and its offline storage needs a secure context too. To serve no web app, remove the
`[web]` table from the config.

## Configuration

The compose file writes `/etc/allmend-server/allmend-server.toml` from `deploy/.env`. For other setups (a
different store, Postgres, telemetry, limits) start from `deploy/allmend-server.toml`. Every key is
documented in `crates/allmend-server/src/config.rs`, and unknown keys are refused.

## Several replicas

With Postgres as the account database (`[storage.accounts] kind = "postgres"`), run as many
`allmend-server` replicas as you like behind a load balancer, on the same store and database: any
replica serves any request, with no sticky sessions, and replicas can be added, stopped or
restarted at any time (docs/spec/05-server.md "Replicas"). Rate limits, the web app's sign-in,
remote MCP sessions and the server copy's history live in Postgres; event streams reach every
replica through Postgres `LISTEN/NOTIFY`. Give each replica the same config. Take a replica out of
the load balancer's rotation before stopping it (SIGTERM stops it gracefully, ending its event and
MCP streams; the clients' next requests go to another replica). SQLite is for one replica only. The compose file here
runs one; `crates/allmend-server/tests/db/cases/replicas.rs` runs two behind a round-robin proxy,
with one restarted mid-run.

## The vault store

- **Any S3-compatible store** works if it supports create-only writes (`If-None-Match: *`). At
  start, `allmend-server` runs the **conditional-write probe**: it writes a probe key twice with a
  create-only write and requires the second write to be refused. If the store ignores the
  condition, `allmend-server` refuses to start, because revisions could then be overwritten silently.
  SeaweedFS passes (the smoke test runs against it). AWS S3 has supported create-only writes since
  2024. For any other store, start `allmend-server` against it and see whether it passes.
- **Turn on bucket versioning**, where the store supports it, so an accidental delete or overwrite
  outside `allmend-server` can be undone. Add a lifecycle rule that expires old non-current versions
  after your recovery window.
- **Turn on server-side encryption** (SSE-S3 or SSE-KMS) for data at rest.
- Give `allmend-server` its own credentials with access to its bucket (or its prefix) only.
- `allmend-server verify <vault-id>` checks one vault in the store: every blob exists and matches its
  hash, the log has no gaps, and it replays. It prints a JSON report and exits 1 on problems:

  ```sh
  docker compose -f deploy/compose.yml exec allmend-server /usr/local/bin/allmend-server verify <vault-id>
  ```

## Backups

- **The account database** (`/var/lib/allmend-server/accounts.db` on the `allmend-server-data` volume) holds
  every account, device, token and membership. Back it up regularly. SQLite must not be copied
  while it is being written, so stop `allmend-server` for the copy (it takes seconds):

  ```sh
  docker compose -f deploy/compose.yml stop allmend-server
  docker run --rm -v allmend_allmend-server-data:/data -v "$PWD":/backup docker.io/library/busybox:1.37.0-musl \
    cp /data/accounts.db /backup/accounts-$(date +%F).db
  docker compose -f deploy/compose.yml start allmend-server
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

Rebuild the image (`make image`) and run `docker compose … up -d`. `allmend-server` applies pending
account-database migrations at start. Back up the account database first.

## Smoke test

`make smoke` builds the image and starts this compose file under a unique project name. It runs
the critical path through the HTTP API: sign up, device login, create a vault, push a change
with a blob, pull it, a second device sees it, an agent token scoped to another vault is refused,
the web app is served at `/` (its page, script and WebAssembly), a browser's cookie sign-in syncs
one change and logs out, an agent completes a task through `/mcp`, then `allmend-server verify`.
It then removes everything (`deploy/smoke.sh`).
