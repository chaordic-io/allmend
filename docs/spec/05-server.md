# 05 — Server, storage, hosting and sharing

## One binary: `allmend-server`

The same Rust binary serves self-hosting and the SaaS. It provides:

- the sync API (04-sync.md) and the WebSocket/SSE notifier;
- the vault store (S3-compatible): the authoritative copy of all vault data;
- the account database (SQLite or Postgres): accounts and access, plus caches;
- a server-side index per vault (for the web app's first load, remote MCP and search),
  which can be rebuilt from the vault store;
- remote MCP at `/mcp`;
- auth, members, roles, tokens;
- the web client as static assets, at `/` from `[web] dir` (R-3.8.19);
- background jobs: blob GC, history compaction, reminders (optional).

## Storage

Vault data at rest lives in object storage, and that copy is authoritative
(docs/decisions/2026-11-25-object-storage-is-the-authoritative-store-for-vault-data-the.md).
The server's vault store is S3-compatible only. Local disk is for clients' working copies.
Self-hosters without a cloud provider run an S3-compatible store next to `allmend-server`, such as
SeaweedFS in Docker.

```toml
[storage.vaults]                  # authoritative vault data
kind = "s3"                       # S3-compatible only (see below)
bucket = "my-vaults"
endpoint = "https://s3.eu-west-1.amazonaws.com"   # any S3-compatible store that passes the conditional-write probe
prefix = "vaults/"

[storage.accounts]                # accounts, access, caches
kind = "sqlite"                   # "sqlite" | "postgres"
path = "/var/lib/allmend-server/accounts.db"
# kind = "postgres"
# url = "postgres://…"
```

### Vault store layout (per vault)

```
<prefix><vault-id>/vault.json                 # format version, vault id, created; written once
<prefix><vault-id>/blobs/<sha256>             # file contents, immutable
<prefix><vault-id>/log/<rev, 12 digits>.json  # one change per revision (04-sync.md), immutable
<prefix><vault-id>/snapshots/<rev>.json       # full manifest (path → hash) at rev, every 100 revs, and the client change ids of the last 1000 revs
<prefix><vault-id>/trash/<sha256>             # blobs GC has marked unreachable; deleted on a later GC run
<prefix><vault-id>/gc/lease/<epoch, 12 digits>.json  # the GC lease epochs, each created with a conditional write (R-3.5.10)
<prefix>.probe/                               # the conditional-write probe's keys
```

- **Commit = create the log object.** A revision exists once `log/<rev>.json` is created with a
  create-only conditional write: `If-None-Match: *` on S3. Blobs are uploaded before the log object that refers to it. The server acknowledges a
  push only after the log object is written.
- **Several replicas are safe.** If two replicas race for the same revision, only one create
  succeeds. The loser re-reads the head, re-checks the per-file CAS (04), and retries at the next
  revision.
- **Conditional-write probe.** On start, and when a store is configured, `allmend-server` writes a probe key
  twice and requires the second write to be refused. It refuses to run against a store that accepts
  both, because ordering would silently break (E13).
- **Durability:** the store is the durable copy. Turning on bucket versioning and the provider's
  server-side encryption is recommended in the setup guide.
- **The account database** holds users, vaults (id, name, owner), memberships, roles, tokens and
  invites; what replicas share so that none keeps state of its own: rate-limit buckets (R-3.8.10),
  remote MCP sessions and the history of the server's copy of each vault (R-3.13.9); the size of
  each blob the store keeps for each vault, for the storage quota (R-3.8.21), derived from the
  store and counted from it again, under GC's lease, for a vault that has none or whose last GC
  pass stopped between deleting blobs and taking out their sizes; and (once built) the server index, a cache derived from the store and rebuilt from
  snapshots and the log when missing or stale. It holds no copy of a vault's head: each `allmend-server`
  process keeps each vault's head revision and manifest in memory, rebuilt from the latest snapshot
  and the log whenever it is missing, and never trusted for a refusal (decision
  2026-11-25-vaultd-sync-api-in-memory-head-cache-streamed-blobs-sse-even). The client change ids
  a retry is recognised by (R-3.9.13) come with it from the snapshot, so a cold load reads only the
  log after the snapshot (decision
  2026-11-26-vaultd-snapshots-carry-the-client-change-ids-of-the-retry-wi).
- **GC:** blobs not reachable from any snapshot or log entry inside the retention window are deleted
  by a periodic mark-and-sweep under a lease. The lease is itself an object created with a
  conditional write. A blob it deletes for good stops counting towards the storage quota
  (R-3.8.21).
- **Backups:** the vault store is self-describing. Back up the account database for accounts and
  access. `allmend-server export <vault> <dir>` writes the vault's files as they are now
  (`<dir>/vault/`) plus its history archive (`<dir>/history.jsonl`, R-3.8.24).

## Deployment

- **Self-host:** the minimal setup is a compose file with `allmend-server` (SQLite) and SeaweedFS,
  set up and started from a checkout by one command, `deploy/self-host.sh` (its env file with
  random store keys kept across runs, the image, compose, ready; the host port and the public
  URL as options; owner 2026-12-26). The data is in the compose project's volumes, or with
  `--data-dir` in a folder the owner chooses (`deploy/compose.data-dir.yml`; owner 2026-12-26). All vault
  data is in the store, and only the SQLite account file is local to `allmend-server`. The image
  carries the web app, and the compose file serves it at `/` (R-3.8.19), and in
  `/usr/share/doc/allmend-server/` the licence and the third-party notices; a browser reaches it
  through the TLS proxy, as the session cookie is `Secure` (R-3.8.17). With Postgres it can
  run several replicas, and the notifier fans out through Postgres `LISTEN/NOTIFY`.
- **Replicas** (docs/proposals/app-sync.md §3.18): with Postgres, any request may reach any
  replica, and a replica can be added, stopped or restarted at any time; no sticky routing. Vault
  data is in the store; accounts, the web session (a device token, R-3.8.17), rate limits
  (R-3.8.10), MCP sessions and the server copy's history (R-3.13.9) are in Postgres; what a
  replica holds in memory (head caches, mirrors, open MCP handlers) is a cache any replica
  rebuilds. SQLite is the one-process option: its rate limits stay in that process.
- **SaaS:** the same binary with Postgres and S3, plus multi-tenant config:
  quotas and signup. Tenancy is the account: a vault belongs to one
  account, and its members can come from any account. That account is its creator's until an
  explicit transfer to another owner; until then its account owner can be neither demoted nor
  removed, so quotas never silently follow a user who left (R-3.8.15).
- **One code path for both** (docs/proposals/app-sync.md §3.16): what differs by host is
  configuration, never a branch in the code. `[signup] mode` says who may sign up (R-3.8.2;
  a mode an operator sets on the Server page wins over it, R-3.8.23), and
  `[hosted]` sets the quotas per account (R-3.8.21); every server checks them, and one without
  `[hosted]` has no limit. Anything only the hosted service needs (billing, plans) lives in a
  separate service of ours that calls the server's API, so self-hosters carry no SaaS code
  (§Q18 (a)).

  ```toml
  name = "Example Cloud"       # GET /info's name; the public URL's host by default
  [signup]
  mode = "open"
  [hosted]
  vaults_per_account = 3       # the vaults an account owns; no limit when left out
  members_per_vault = 10       # a vault's members and open invites; no limit when left out
  storage_per_account = 10737418240  # bytes stored for the vaults an account owns, at most 2^53-1; no limit when left out
  ```
- **Moving a vault between servers** (docs/proposals/app-sync.md §3.16, §Q21 (a)), SaaS to
  self-hosted and back, so there is no lock-in: export its history archive from one server (the
  app's Server page, `GET /vaults/{id}/export`, or `allmend-server export`) and import it into the
  other (the Server page, `POST /vaults/import`, or `allmend-server import <archive> --owner
  <email>`). The new vault has the same files and every change with its author and time; versions
  the old server's GC had removed fold its oldest history into opening revisions, and the other
  server's people are never named as this one's (R-3.8.24). `make smoke` moves a vault this way.
- **Administration:** the server's first account is its operator until the role is handed over
  or shared: an operator can make other accounts operators and stop being one, the role kept only
  in the account database (R-3.8.23). On the app's Server page an operator sees every account,
  changes who may sign up and disables or removes accounts; everything else an operator sets is
  the config file and the command line.
- **What an app reads from a server:** `GET /info` gives its name, URL, who may sign up, the ways
  to sign in and the limits (R-3.8.20), and `/.well-known/allmend` names the server, for an
  organisation to publish on its own domain (R-3.8.22).

## Identity and auth

- **Users:** email plus OIDC (SaaS: Google, GitHub, Apple; self-host: local password,
  optionally an OIDC provider).
- **Device tokens:** issued at login on each client, revocable from settings. The web app holds
  its device token in an `HttpOnly; Secure; SameSite=Strict` session cookie its scripts never
  see; every request the cookie signs in that changes anything also needs `X-Allmend-Client: web`
  (R-3.8.17).
- **Client errors:** apps report their internal errors to `POST /client-errors`, logged once and
  counted by platform and code (R-3.8.18).
- **Agent tokens:** named, scoped to a vault or set of vaults, with a role (03).
- **MCP over HTTP:** OAuth 2.1 with dynamic client registration, as the MCP spec
  requires. Consent picks the vaults and role.

## Sharing

- **Unit of sharing: the vault.** Roles (see docs/SPEC.md section 2):
  - `owner`: manage members and settings, delete the vault;
  - `editor`: read and write all files;
  - `viewer`: read only.
- **No per-file permissions in v1.** Queries, backlinks, search and link previews would
  leak restricted content anyway. Content that needs different access goes in a
  different vault.
- **Handles:** each member has a vault-local handle (`sam`) used by `@assign(sam)`.
  The server maps handles to users. In local-only vaults handles are just text.
- **Invites:** by email or link, with a role, expiry and revocation. The link carries the
  server's address with the invite, and opens the server's web app to join (R-3.8.22,
  R-3.6.174), so joining a vault on a self-hosted server needs no address typed.
- **Multiple vaults per client:** a typical setup is a personal vault plus several
  shared ones. The client mounts all of them, and aggregate views (Today, Upcoming,
  Assigned to me) span vaults (06-ux.md).

## Security notes

- TLS everywhere. At-rest encryption comes from the storage layer (S3 SSE, encrypted disks).
- No end-to-end encryption in v1. The server needs plaintext for its index, remote MCP
  and merges done on behalf of remote MCP. Self-hosting is the answer for users who
  need the operator to see nothing. E2EE vaults could come later as a mode that turns
  off server-side features.
- Membership, roles and tokens are never stored in vault files (01).
- Rate limits per token. Every write is audited (actor, rev).
