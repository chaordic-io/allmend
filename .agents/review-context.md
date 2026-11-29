# Review context

This project's specifics for each review lens. The checklists (the discipline plugin's reviewer agents) are generic; each
reviewer reads its lens's section here first. Keep each section short: facts a
reviewer needs (paths, commands, sizes, rules), not explanations.

**Project:** offline-first markdown tasks and notes. A Rust core (`crates/vault-core`) is used natively
and as WASM. Tauri 2 shells with a React UI (`app/`). A multi-tenant Rust server (`crates/allmend-server`)
keeps vault data in an authoritative object store (S3-compatible: blobs, a log created with conditional
writes, snapshots) and accounts in SQLite or Postgres. A CLI (`crates/vault-cli`). MCP is
offered over stdio and HTTP. Most of this is planned; paths take effect as code lands.

## security

- Rules: docs/SPEC.md section 2 (roles), docs/spec/05-server.md (identity, sharing, security notes),
  docs/spec/03-agents-mcp-cli.md (tokens).
- Isolation: the vault is the tenant boundary. Every `allmend-server` data access is scoped by vault ID and
  checked against the caller's role (user, device or agent token) before it touches the account database or the vault store.
  A vault ID from a request is never trusted without that check. Each access path has a cross-vault test.
- Never in vault files: membership, roles, tokens. Tokens are stored hashed. Vault content is
  untrusted input everywhere: in the parser, in rendering (no raw HTML injection in the UI), in MCP
  tool output, and in path handling (no `..` and portable paths only, docs/spec/01-vault-format.md).
- MCP over HTTP: OAuth 2.1 per the MCP authorization spec. Viewer tokens get the read tools only.

## behaviour

- Highest cost of mistakes: commit ordering in the vault store (a revision exists only once its log object is created conditionally; acknowledge only after that); the 3-way merge (no text may ever be lost, docs/spec/04-sync.md); task
  syntax parse/write round-trips (docs/spec/01-vault-format.md); recurrence and its idempotency rule;
  which project a task belongs to; the role checks (docs/SPEC.md section 2); floating dates and timezones.
- Text marked `(assumed …, not confirmed)` is not a settled rule: raise a question rather than treat it as decided.

## tests

- Rust: `cargo test`, `cargo llvm-cov` with thresholds; app: `npx vitest run --coverage` (planned).
- Property and fuzz tests: proptest and cargo-fuzz (parser round-trip, merge never drops text, query
  parser), fast-check (UI-side logic).
- Real services: testcontainers-rs for Postgres and SeaweedFS (S3) in `allmend-server` tests. Never mock the database
  or the blob store.
- Isolation: every `allmend-server` data-access path has a cross-vault isolation test.

## architecture

- **Layers and what each may import:** `vault-core` domain modules (format, query, merge) are pure,
  with no IO. The core's IO adapters (fs, index database, network) sit behind traits. `vault-cli`,
  `allmend-server` and `app/src-tauri` compose the core and do IO, and hold no format or merge logic.
  `app/src` (React) calls the core through Tauri commands or WASM, and never parses or writes
  markdown itself (E12).
- **Invariants:** the files are the source of truth (E11); only the core writes vault markdown, with
  minimal line-level writes (E12); merges keep all text (E13); every write carries an actor.

## duplication

- `npx --yes jscpd@4 --reporters console` over `crates/` and `app/src` (planned).
- Shared machinery: `vault-core` for anything about the format, queries or merging.

## simplicity

- **Seams kept on purpose:**
  - the account database over SQLite and Postgres (self-host and SaaS);
  - the core's IO adapters (native vs WASM/OPFS).
- **Shared machinery to use instead of re-building:** `vault-core`; `Intl` for locale formatting.

## performance

- Benchmarks: `cargo bench` for the parser, the indexer and the merge (planned).
- Expected sizes:
  - a personal vault of 10,000 notes and 50,000 tasks indexes from cold in under 10 s on a laptop;
  - a query answers in under 50 ms;
  - quick capture saves in under 3 s, end to end;
  - a SaaS server handles thousands of vaults.
- Client weight: the web build loads the core as WASM. Keep the initial bundle lean and load the
  editor lazily.

## supply-chain

- Scans: `cargo audit`, `cargo deny check` (licences and advisories), `npm audit --omit=dev` (planned).
- Ecosystems: Cargo (`Cargo.toml`, `Cargo.lock`), npm (`app/package.json`, `app/package-lock.json`),
  GitHub Actions pinned by commit SHA, tools pinned in `mise.toml`.
- npm installs with `ignore-scripts` unless a package is explicitly allowed.
- Licences: the product is distributed (desktop and mobile apps, a self-hostable server). Flag
  AGPL, SSPL, GPL in linked code, and unlicensed packages, until the product's own licence is decided.

## contracts

- Contracts:
  - the vault file format (docs/spec/01-vault-format.md), a published format that agents and
    every client depend on;
  - the sync API between clients and `allmend-server` (docs/spec/04-sync.md; the OpenAPI document is
    generated from `allmend-server` when it is built);
  - the MCP tool schemas (docs/spec/03-agents-mcp-cli.md);
  - the CLI's `--json` output.
- Consumers on old versions: mobile and desktop app versions in the field talk to newer servers,
  and agents keep using older MCP tool shapes and older vault files. Format and API changes must be
  backward compatible or versioned.
- Breaking-change checks (planned): `oasdiff breaking` for the sync API, and golden-file tests for
  the format and the MCP schemas.

## localisation

- Locales: en-US (default), en-GB, de-DE, de-CH, fr, it, es, nl, sv, da, nb, fi.
- Catalogues: `app/src/i18n/locales/<locale>.json` (planned). `allmend-server` emails and error messages are
  localised too. API error codes stay language-neutral.
- Register and variants: docs/SPEC.md section 5. de-CH never uses ß. Dates and numbers are formatted
  through `Intl`, never by hand.
