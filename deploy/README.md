# Self-hosting allmend-server

`allmend-server` is the sync server (docs/spec/05-server.md). The minimal setup is this directory's compose
file: `allmend-server` with its SQLite account database on a volume, and SeaweedFS as the S3-compatible
vault store. All vault content (blobs, the change log, snapshots) lives in the store; only the
account database (users, devices, tokens, memberships) is local to `allmend-server`.

## Run it

You need git and Docker with the compose plugin (Podman's Docker API works too; with only
the `podman` command, set `ALLMEND_DOCKER=podman`). From the checkout, one command sets up and
starts everything:

```sh
deploy/self-host.sh --port 8090           # or: make self-host PORT=8090
```

It writes `deploy/.env` the first time, with random S3 keys (only you can read the file), builds
the `allmend-server:local` image, starts the compose file and waits until `/readyz` answers. It
refuses a port another program holds. Run it again to change a setting or to upgrade: the keys and
the data are kept, and only what you pass changes. Its options:

| Option | Default | |
|---|---|---|
| `--port N` | 8080 | the host port the server listens on |
| `--public-url URL` | `http://localhost:<port>` | the address clients use: your `https://` address behind a TLS proxy |
| `--bind ADDR` | `127.0.0.1` | the host address; see below |
| `--signup first-user\|open` | `first-user` | who may sign up |
| `--data-dir DIR` | the volumes | keep the data in this folder instead; see below |
| `--no-build` | | start with the image already built |

`deploy/self-host.sh status` shows the containers and `deploy/self-host.sh stop` stops them; the
data stays in the volumes `allmend_allmend-server-data` (the account database) and
`allmend_seaweedfs-data` (the vaults), on this computer's disk (`docker volume inspect` shows
where; with rootless Podman, under `~/.local/share/containers/storage/volumes/`).

To keep the data in a folder of your choosing, such as a disk you back up, pass `--data-dir`
on the first run:

```sh
deploy/self-host.sh --port 8090 --data-dir ~/allmend-server-data
```

`DIR/seaweedfs` then holds the vaults and `DIR/server` the account database; later runs keep the
folder without the option. The script hands `DIR/server` to the server's user (uid 65532) from
inside a container, so it works with rootless Podman too. It refuses to switch to a folder
while the volumes exist, or to another folder while the old one holds data, so an empty server
never starts beside your data: stop it, move the files yourself, then run again. The folder holds
the store's own files, not markdown (your readable copy is the vault folder on your computer).
With rootless Podman its files belong to your sub-uids, so back it up with
`podman unshare tar -czf backup.tgz -C ~/allmend-server-data .` while the server is stopped.
By hand: add `-f deploy/compose.data-dir.yml` after `-f deploy/compose.yml`, with
`ALLMEND_DATA_DIR` set in `deploy/.env` and `DIR/server` owned by uid 65532 as the engine maps it
(`podman unshare chown 65532:65532 DIR/server`, or `sudo chown` with rootful Docker).

The same by hand:

```sh
cp deploy/.env.example deploy/.env        # set S3_ACCESS_KEY, S3_SECRET_KEY, ALLMEND_SERVER_PUBLIC_URL
make image                                # builds allmend-server:local from deploy/allmend-server/Dockerfile
docker compose -f deploy/compose.yml --env-file deploy/.env up -d
curl -fsS http://localhost:8080/readyz    # {"status":"ready"}
```

### Your vaults on it

On the same computer, the desktop app reaches the server over plain `http://localhost:<port>`
(SPEC R-3.4.33): Settings → Accounts → **Sign in to a server**, with that address; create your
account there the first time (it becomes the server's operator). Then, for a vault you already
have, Settings → Vaults → **Upload to server…** next to it: the vault's files go to the server and
the folder stays where it is, syncing from then on. Other devices sign in and use **Open from
server…**. The CLI in a synced vault signs in with `allmend login http://localhost:<port>`.
Browsers, other computers and phones need HTTPS (below, and "The web app").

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

  With a data folder (`--data-dir DIR`), the database is `DIR/server/accounts.db`, not on the
  volume (which then holds nothing): stop the server (`deploy/self-host.sh stop`), copy that
  file (`podman unshare cp DIR/server/accounts.db ~/accounts-$(date +%F).db` under rootless
  Podman, as its files belong to your sub-uids), then start it again with `deploy/self-host.sh --no-build`.

  With Postgres (`[storage.accounts] kind = "postgres"`), use `pg_dump` or your provider's
  backups instead.
- **The vault store** holds the vaults themselves. With SeaweedFS in this compose file, back up
  the `seaweedfs-data` volume (with a data folder, `DIR/seaweedfs` instead, while the server is
  stopped: `podman unshare tar -czf vaults.tgz -C DIR seaweedfs` under rootless Podman), or
  replicate the bucket to another store. With a hosted S3,
  versioning plus cross-region replication is the usual choice.
- History is kept in the store: every change for 30 days, then daily snapshots
  (`[gc] retention_days`).
- A deleted vault is kept, restorable by its account owner (`POST /vaults/{id}/restore`), for 30
  days; then GC purges its data from the store and its record from the account database
  (`[gc] deleted_vault_days`). Backups taken before the purge still hold it.

## Upgrading

Run `deploy/self-host.sh` again: it rebuilds the image and restarts the containers with the
settings in `deploy/.env`, a data folder included. By hand, rebuild the image (`make image`) and
run the same `docker compose -f deploy/compose.yml … --env-file deploy/.env up -d` the server was
started with: with a data folder, `-f deploy/compose.data-dir.yml` after `-f deploy/compose.yml`.
Leaving it out starts an empty server on the volumes beside your data, open to a first-user
sign-up. `allmend-server` applies pending account-database migrations at start. Back up the
account database first.

## Smoke test

`make smoke` builds the image and starts this compose file under a unique project name. It runs
the critical path through the HTTP API: sign up, device login, create a vault, push a change
with a blob, pull it, a second device sees it, an agent token scoped to another vault is refused,
the web app is served at `/` (its page, script and WebAssembly), a browser's cookie sign-in syncs
one change and logs out, an agent completes a task through `/mcp`, then `allmend-server verify`.
It then removes everything (`deploy/smoke.sh`).
