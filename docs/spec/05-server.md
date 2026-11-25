# 05 — Server, storage, hosting and sharing

## One binary: `vaultd`

The same Rust binary serves self-hosting and the SaaS. It provides:

- the sync API (04-sync.md) and the WebSocket/SSE notifier;
- blob storage (local disk or S3-compatible);
- the metadata store (SQLite or Postgres);
- a server-side index per vault (for the web app's first load, remote MCP and search),
  which can be rebuilt from blobs;
- remote MCP at `/mcp`;
- auth, members, roles, tokens;
- the web client as static assets;
- background jobs: blob GC, history compaction, reminders (optional).

## Storage

```toml
[storage.blobs]
kind = "s3"                       # "fs" | "s3"
bucket = "my-vaults"
endpoint = "https://s3.eu-west-1.amazonaws.com"   # any S3-compatible store (R2, MinIO, B2, …)
prefix = "blobs/"
# kind = "fs"
# path = "/var/lib/vaultd/blobs"

[storage.metadata]
kind = "sqlite"                   # "sqlite" | "postgres"
path = "/var/lib/vaultd/meta.db"
# kind = "postgres"
# url = "postgres://…"
```

- **Blobs** are keyed by `sha256`, written once, never modified. This suits S3 well:
  no overwrite races, and they can be cached forever.
- The **metadata store** holds users, vaults, memberships, tokens, revisions, manifests
  and the change log. It needs transactions for per-file CAS and rev ordering, so it is
  not kept in object storage.
- **GC:** blobs not reachable from any manifest inside the retention window are deleted
  by a periodic mark-and-sweep.
- **Backups:** for self-hosting, back up the metadata DB plus the blob store, or use
  `vaultd export <vault>`, which writes a plain folder of markdown plus a history archive.

## Deployment

- **Self-host:** a single container (`vaultd` with SQLite and fs) is the minimal setup.
  Adding S3 makes the server stateless apart from the SQLite file. With Postgres it can
  run several replicas, and the notifier fans out through Postgres `LISTEN/NOTIFY`.
- **SaaS:** the same binary with Postgres and S3, plus multi-tenant config:
  quotas, billing hooks and signup. Tenancy is the account: a vault belongs to one
  account, and its members can come from any account.

## Identity and auth

- **Users:** email plus OIDC (SaaS: Google, GitHub, Apple; self-host: local password,
  optionally an OIDC provider).
- **Device tokens:** issued at login on each client, revocable from settings.
- **Agent tokens:** named, scoped to a vault or set of vaults, with a role (03).
- **MCP over HTTP:** OAuth 2.1 with dynamic client registration, as the MCP spec
  requires. Consent picks the vaults and role.

## Sharing

- **Unit of sharing: the vault.** Roles:
  - `owner`: manage members and settings, delete the vault;
  - `editor`: read and write all files;
  - `viewer`: read only.
- **No per-file permissions in v1.** Queries, backlinks, search and link previews would
  leak restricted content anyway. Content that needs different access goes in a
  different vault.
- **Handles:** each member has a vault-local handle (`sam`) used by `@assign(sam)`.
  The server maps handles to users. In local-only vaults handles are just text.
- **Invites:** by email or link, with a role, expiry and revocation.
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
