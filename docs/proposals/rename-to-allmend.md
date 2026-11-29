---
title: Rename the product from Mimirbase to Allmend
status: built                # proposal | accepted | building | built | dropped
date: 2026-11-29
area: [product, brand]
decisions: [2026-11-29-the-product-is-renamed-to-allmend]
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

> **State on 2026-11-29 (read first).** While this proposal was being written, the product owner
> answered three of its questions, recorded in
> docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md: the server binary is
> **`allmend-server`**; there is **no migration** ("no need for migrations, just rename."); the rename
> comes **before test build 3** so they test it there. §3 builds that plan. The migration design asked
> for in the brief is kept in §4 (option M2) as the option turned down, so it can be picked up quickly
> if a tester's vault ever needs it; §3.6 lists the manual steps that replace it.

## Request (verbatim)

"I am leaning allmend, because it is two syllables, less likely to be misspelled or pronounced. The
metaphor is lost on non-German speakers, but that is fine." (product owner, 2026-11-29)

On allmend.com (for sale, 5000+): "Not buying it now." (product owner, 2026-11-29)

"the trademark is clean." (product owner, 2026-11-29)

"So, can we queue up a rename to allmend? It should probably come before the test build for me to
test out. allmend-server instead of allmendd is ok." and "no need for migrations, just rename."
(product owner, 2026-11-29, as quoted in docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md)

## Summary

- Rename everything a user, an agent or an operator sees from Mimirbase to **Allmend**: the app's
  name, window title, sidebar, bundle (`Allmend_<version>_amd64.AppImage`), identifier
  `app.allmend`, the CLI **`allmend`**, the server **`allmend-server`** (crate, image, config and data
  paths, env vars `ALLMEND_SERVER_*`), the vault folder **`.allmend/`**, the CLI's env vars
  `ALLMEND_*`, the user config folder, the keychain service, the MCP server name and `allmend://guide`,
  the AGENTS.md markers `<!-- allmend:start -->`, the spec, the docs and the 12 catalogues.
- Internal names stay: the crates `vault-core`, `vault-cli`, `vault-mcp`, `vault-store`,
  `vault-wasm`, `vault-app`, npm `vault-app`, `vault-wasm-js`, the review unit ids, and "vault" as the
  word for a workspace. Only the server crate is renamed (`crates/mimirbased` →
  `crates/allmend-server`), as the 2026-11-27 rename did, because its name is the program's name.
- **No migration** (product owner): no code reads or moves `.mimirbase/`, the old user folders or
  the old keychain entries. Testers rename by hand with the steps in §3.6 (`mv .mimirbase .allmend`,
  log in again, re-add MCP configs). One small guard is proposed (Q3): opening a folder that has
  `.mimirbase/` and no `.allmend/` refuses with the `mv` command instead of silently making a second,
  default `.allmend/config.toml` beside the old one.
- The literal `.mimirbase` is spelled out in about 30 places of production code
  (`crates/vault-core/src/vault/fs/mod.rs:25`, `paths/mod.rs:243`, `vault/mod.rs:1037`, …);
  the rename replaces them with **one constant** (`VAULT_DIR = ".allmend"`) that every other path is
  built from *(convention, E2)*, so a later rename is a one-line change.
- A gate check (`make name-check`) fails on any "mimirbase" outside an allow-list of history files,
  so nothing is missed now or comes back later *(convention)*.
- History stays as written: decision files, `.agents/HISTORY.md`, the review ledger and history,
  built proposals. Living docs (SPEC, `docs/spec/*`, CLAUDE.md, deploy README, accepted and open
  proposals, `.agents/` current-state files, business-model positioning) are renamed.
- Brand to-dos for the owner: register **allmend.dev** before going public, optionally
  getallmend.com; keep the three Mimirbase domains as redirects for a year (Q9); optionally a
  lawyer's opinion on Allmend AG.
- Effort: about 7 hours of agent time in 8 steps, then the usual review loop, gate, both e2e suites,
  smoke and AppImage as the step's verification. Order: before test build 3 (decision of 2026-11-29).

## Assumptions

None of these is settled by the request, the spec or a decision; each is Q-numbered.

1. Display name is **"Allmend"**, one capital, never "AllMend" or "ALLMEND" in running text (Q1).
2. Bundle identifier **`app.allmend`**, the reverse of the owned allmend.app, as `app.mimirbase` was
   (Q2).
3. The old-folder guard (refuse and say `mv`) is acceptable within "no migration" (Q3).
4. Old env vars (`MIMIRBASE_*`, `MIMIRBASED_*`) are not read at all; the server refuses to start when
   one is set, so a self-hoster's old `.env` never runs a server on silent defaults (Q4).
5. The desktop app's device settings (theme, language, date format) and remembered folders reset,
   because they live in folders named after the identifier (Q5).
6. No `mimirbase` shim binary (Q6).
7. The three Mimirbase domains are kept as redirects for a year, then reviewed (Q9).

## Purpose fit

SPEC 0: the product is used daily by the product owner first, then by individuals and small teams,
and agents are users too. A name that is easy to say, spell and type helps every one of those: word of
mouth, search, typing `allmend` in a terminal and in agent configs, and agents writing the command
right. It touches no non-goal. The commons metaphor fits the positioning in SPEC 0 (a shared workspace
where people and agents work as equals, in files you own).

## 1. Current state

Found with `git grep -i mimirbase` on 2026-11-29: **about 190 tracked files**, plus 72 files whose
path contains `mimirbased`. By area (files): `crates/vault-core` 49, `crates/mimirbased` 43 (the whole
crate), `app/src` 24, `docs/proposals` 16, `docs/decisions` 13, `crates/vault-cli` 8,
`crates/vault-mcp` 7, `app/src-tauri` 7, `docs/spec` 6, `crates/vault-wasm` 6,
`crates/test-support` 5, `deploy` 6, `.agents` 5, `.claude/review` 3, and `Makefile`, `Cargo.toml`,
`Cargo.lock`, `CLAUDE.md`, `.github/workflows/release.yml`, `app/index.html`. Most occurrences:
`docs/SPEC.md` (150), `crates/vault-core/src/vault/guide.rs` (47), `crates/vault-mcp/src/guide.rs`
(38), `app/src-tauri/tests/core_bridge.rs` (38), `docs/spec/03-agents-mcp-cli.md` (37).

There is no About dialog, no root README, no LICENSE file and no custom HTTP User-Agent today (reqwest's
default is sent); none needs renaming.

### 1.1 Must change for users (user-, agent- or operator-visible)

| What | Today | New | Where |
|---|---|---|---|
| App name, window title | `Mimirbase` | `Allmend` | `app/src-tauri/tauri.conf.json:3,16`; `app/index.html:8`; `app/src/product.ts:5` (shown in `app/src/shell/Sidebar.tsx:171`); `app/src/test/demo/index.html:7` |
| Bundle identifier | `app.mimirbase` | `app.allmend` (Q2) | `tauri.conf.json:5`; it also names the app's config folder (`mounts.json`, `app/src-tauri/src/lib.rs:135`, `core.rs:67`) and the webview's data folder **(verify per OS)** |
| Desktop binary, bundles, desktop entry | `mimirbase-app`; `Mimirbase_<v>_amd64.AppImage`, deb/rpm/dmg/msi named from `productName` | `allmend-app`; `Allmend_<v>_…` | `app/src-tauri/Cargo.toml:15`; `app/src/test/e2e/fixtures.ts:55`; Makefile:20; the `.desktop` file and package names are generated by the Tauri bundler from `productName` and the binary **(verify)** |
| App icons | generic file names (`icons/32x32.png`, `icon.icns`, …) | unchanged names; check the artwork carries no name | `app/src-tauri/icons/` |
| CLI binary and clap name | `mimirbase` | `allmend` | `crates/vault-cli/Cargo.toml` `[[bin]]`; `crates/vault-cli/src/cli.rs:9`; every message naming a command (`commands.rs:86,192`, `remote.rs:235,295,427,510,579,597`, `vault-core/src/vault/mod.rs:79`, `lint/mod.rs:637-638`, `ops/mod.rs:195`) |
| CLI env vars | `MIMIRBASE_LOG`, `MIMIRBASE_KEYRING`, `MIMIRBASE_EMAIL`, `MIMIRBASE_PASSWORD` | `ALLMEND_*` | `vault-cli/src/main.rs:42`, `remote.rs:91,385-387`; `app/src-tauri/src/lib.rs:21,27` (app's `MIMIRBASE_LOG`) |
| User config folder | `$XDG_CONFIG_HOME/mimirbase/credentials` (else `~/.config/…`, on every OS as coded) | `…/allmend/credentials` | `vault-cli/src/remote.rs:94-99`, module doc `remote.rs:7` |
| Keychain service, fallback device name | `mimirbase` | `allmend` | `remote.rs:34,394` |
| Vault folder | `.mimirbase/` (`config.toml`, `local/` with `write.lock`, `history/`, `sync/`, `search/`, `index.cache`, `remote.json`, `credentials`, `case-rename.json`, `web-folder-id`) | `.allmend/` | constants: `vault-core/src/vault/fs/mod.rs:25` (`LOCAL_DIR`), `:28` (`TEMP_MARKER` `.mimirbase-tmp-` → `.allmend-tmp-`), `:346`; `vault/config.rs:11,478`; `history/mod.rs:31-48`; `sync/state.rs:12-18`; `vault/case_rename.rs:16`; `paths/mod.rs:243`; `vault/mod.rs:1037`; `vault/fs/native.rs:90`, `memory.rs:60`; `vault-wasm/js/src/storage.ts:72,82,427`; `vault-cli/src/commands.rs:81`, `remote.rs:60,103,645`; `app/src-tauri/src/core.rs:193,224,495,550`; `app/src-tauri/src/attach.rs:361` |
| Error texts naming the folder | `` `.mimirbase/config.toml` … `` | `.allmend/…` | `vault/mod.rs:76,79,97`; `vault/config.rs:72,75,482`; `ops/mod.rs:238`; `session/attach.rs:281`; `sync/state.rs:104`; `sync/wire.rs:724`; `remote.rs:438` |
| AGENTS.md managed block | `<!-- mimirbase:start -->`, `<!-- mimirbase:guide-version 11 -->`, `<!-- mimirbase:end -->`; text says "Mimirbase vault", `mimirbase …` commands, `.mimirbase/local/` | `<!-- allmend:start -->` etc., `GUIDE_VERSION` 12, text renamed | `vault-core/src/vault/guide.rs:10-30,77-152,165` (the hash test pins text to version) |
| Full guide, MCP | server name `mimirbase`, title `Mimirbase`, resource `mimirbase://guide` "Mimirbase guide for agents", tool and guide text naming commands | `allmend`, `Allmend`, `allmend://guide` | `vault-mcp/src/server.rs:467,518`; `vault-mcp/src/guide.rs:15` and its text; `vault-mcp/src/service.rs:182` (`mimirbase mcp --instance`) |
| Quick-capture fallback | system shortcut bound to `mimirbase add --gui` | `allmend add --gui` | `app/src-tauri/src/quick_capture.rs:5`; `app/src/platform/api.ts:18`; spec 06 "Desktop specifics" |
| App catalogues (12 locales) | `error.duplicateBlockerId` says `mimirbase lint --fix` | `allmend lint --fix` | `app/src/i18n/locales/*.json:40` (all 12); no other product name in the catalogues |
| Server binary, crate, lib | `mimirbased`, `crates/mimirbased`, `use mimirbased::…` | `allmend-server`, `crates/allmend-server`, `allmend_server` | `Cargo.toml` workspace member; `crates/mimirbased/Cargo.toml`; `src/main.rs:4`; `src/cli.rs:14,62,71,79,109` |
| Server env vars | `MIMIRBASED_CONFIG`, `MIMIRBASED_ACCOUNTS_URL`, compose's `MIMIRBASED_PUBLIC_URL/PORT/BIND/SIGNUP/LOG/IMAGE` | `ALLMEND_SERVER_*` | `src/cli.rs:20`; `src/config.rs:68,617`; `deploy/compose.yml`; `deploy/.env.example`; `deploy/smoke.sh:15-18`; Makefile:115 |
| Server paths | `/etc/mimirbased/mimirbased.toml`, `/var/lib/mimirbased/accounts.db`, `/usr/local/bin/mimirbased` | `/etc/allmend-server/allmend-server.toml`, `/var/lib/allmend-server/`, `/usr/local/bin/allmend-server` | `src/cli.rs:21`; `deploy/mimirbased/Dockerfile`; `deploy/compose.yml`; `deploy/mimirbased.toml`; spec 05 line 34 |
| Container image, compose project, volume, service | `mimirbased:local`, project `mimirbased`, volume `mimirbased-data`, S3 identity `mimirbased`, OCI title `mimirbased` | `allmend-server:local`, project `allmend`, `allmend-server-data`, identity `allmend-server` | `deploy/compose.yml`; Dockerfile LABEL; `.github/workflows/release.yml:3,67-85` (artifact `mimirbased-image`); Makefile:115-126 |
| Server telemetry | OTel `service.name` `mimirbased`; metrics `mimirbased.gc.pass.duration`, `.gc.vaults`, `.gc.purged_vaults`; log lines "mimirbased listening/stopped/failed" | `allmend-server`; `allmend_server.gc.*`; "allmend-server listening" | `src/telemetry.rs:140,318-326`; `src/server.rs:58,73`; `src/cli.rs:109`; `test-support/src/mimirbased.rs:150` waits for the listening line |
| Server HTTP contract | problem type `urn:mimirbased:problem:<code>` | `urn:allmend:problem:<code>` (no client parses it; grep 2026-11-29) | `src/http/error.rs:269`; spec 05 / SPEC 3.9 |
| Server ids (opaque, new rows only) | OAuth client ids `mimirbased-client-<id>`, sync instance `mimirbased-<id>` | `allmend-client-…`, `allmend-server-…` | `src/db/oauth.rs:98`; `src/sync.rs:308`; existing rows stay valid (opaque strings) |
| Postgres notify channel | `mimirbased_revs` | `allmend_revs` (every instance upgraded together) | `src/db/mod.rs:145` |
| Server-refused paths | pushes under `.mimirbase/local/` (any case) | `.allmend/local/` | `vault-core/src/sync/wire.rs:721-724`; `mimirbased/src/sync.rs:1020-1021` |
| Server sign-in pages | product name not used; only catalogue comments | comments only | `crates/mimirbased/locales/*.toml:1`, `src/catalogue.rs:1-2` |
| Web build | page title; OPFS/picked-folder vaults hold `.mimirbase/` paths; history-state key `mimirbase:route-replaced`; DOM ids `mimirbase-diagram-N`, attribute `data-mimirbase-style` | `Allmend`; `.allmend/`; `allmend:route-replaced`, `allmend-diagram-N`, `data-allmend-style` | `app/index.html:8`; `vault-wasm/js/src/storage.ts`; `app/src/routing/useRoute.ts:5`; `app/src/shell/editor/diagram.ts:119`, `diagramStyles.ts:16` |
| Search index field names | `mimirbase_stemmed`, `mimirbase_written` | `allmend_stemmed`, `allmend_written` | `vault-core/src/search/engine.rs:102-103`; derived, rebuilt (the index folder is new anyway) |

### 1.2 Internal, may keep

| What | Recommendation |
|---|---|
| Crate and package names `vault-core`, `vault-cli`, `vault-mcp`, `vault-store`, `vault-wasm`, `vault-app` (lib `vault_app`), `test-support`, npm `vault-app` and `vault-wasm-js` | **Keep** *(convention, as the 2026-11-27 rename)*: never shown to users (`publish = false`), "vault" is the product's word for a workspace, and renaming churns every `use` line for nothing. Only `[[bin]] name` changes. |
| `crates/mimirbased` | **Rename** to `crates/allmend-server` *(convention, as `vaultd` → `mimirbased`)*: its name is the program's name in every doc, log line and `use`. |
| `test-support`'s `Mimirbased`, `mimirbased_binary()`, `mimirbased_storage()`, `target/mimirbased-e2e` | Rename to `Server`, `server_binary()`, `server_storage()`, `target/allmend-server-e2e` *(convention)*. |
| Review unit ids (`vaultd-http`, …) in `.claude/review/units.json` | **Keep ids**, change the 39 paths `crates/mimirbased/**` → `crates/allmend-server/**`; `.claude/review/project.json` `name` → `Allmend`. |
| `Cargo.lock` | Regenerated by cargo, never hand-edited (E2). |
| `crates/vault-wasm/proptest-regressions/tests.txt` (2 mentions in recorded values) | **Keep**: generated seeds; the comment records the shrunk value at the time. |
| `.claude/review/history.jsonl`, `ledger.jsonl`, `trees.jsonl` | **Keep**: history. |
| "vault", `vault_id`, `/vaults/{id}`, `vault://` URIs, OAuth scopes `vault.read`/`vault.write`, `x-vault` | **Keep** (glossary word, not the product name). |

### 1.3 Docs

| Doc | Do |
|---|---|
| `docs/SPEC.md` (title, SPEC 0 positioning, ~150 mentions), `docs/spec/01`–`06` | Rename. Line 1 becomes "Allmend: product and technical specification". |
| `CLAUDE.md` (title, layout, commands, the server name in two rules) | Rename. |
| `deploy/README.md` (31), `deploy/*` | Rename; add a short "Coming from mimirbased" note (§3.6). |
| `.agents/STATUS.md`, `ENVIRONMENT.md`, `review-context.md`, `README.md`, the work file | Rename current state; `.agents/HISTORY.md` keeps what it says. |
| `docs/decisions/*` (13 files) | **Keep text and file names** as written, with one amendment line in the new decision ("read `mimirbase`, `mimirbased`, `.mimirbase/` in earlier decisions as `allmend`, `allmend-server`, `.allmend/`"), as the 2026-11-27 rename did. The old naming decision already has `superseded-by` set. `docs/DECISIONS.md` is the index (regenerated by `discipline`). |
| Proposals with status `proposal`, `accepted` or `building` (agent-collaboration, approvals, attachments, build-assumptions, business-model, calendar, insights, local-core, notifications, procedures, projects-tasks-notes-ux, search-and-rag, sync-server, version-history, web-clipper) | Rename: their build steps are still to be built, and a builder must not build an old name. |
| Built proposals (project-archiving) | Keep as written. |
| `docs/proposals/business-model.md` positioning lines 45, 54, 64 | Rename ("**Allmend is where you and your agents get work done together.**"). |
| This proposal | Keeps the old names (it is about them). |

## 2. Requirements and sources

- **Never lose an edit; the markdown files are the source of truth** (CLAUDE.md). A rename without a
  migration loses no markdown: every note and task stays where it is. What a vault from an earlier test
  build loses until renamed by hand is derived or device-local state: its settings in
  `.mimirbase/config.toml` (the new folder would get defaults), history (undo, the Changes feed), the
  sync state, the search index (rebuilt) and stored credentials. The guard in Q3 makes that a refusal
  with instructions instead of a silent fresh start.
- **Every write has an actor.** The rename itself writes nothing in a vault (no migration). The
  AGENTS.md refresh after the version bump is written as the actor `system`, as today
  (`vault-core/src/vault/mod.rs:346-356`).
- **Translations are written for the market.** The 12 catalogues change only a command name inside
  quotes, which is not translated. Note for later copy: in German "Allmend" is a real feminine noun
  ("die Allmend", in Switzerland also a place name), so de-DE and de-CH copy uses the name without an
  article where it can ("mit Allmend", "Allmend synchronisiert …"), and never declines it *(convention;
  SPEC 5)*.
- **Tauri folders.** `app_config_dir()` is the OS config folder joined with the bundle identifier
  (Linux `~/.config/<identifier>/`, macOS `~/Library/Application Support/<identifier>/`, Windows
  `%APPDATA%\<identifier>\`); the webview's storage is under the identifier too (WebKitGTK
  `~/.local/share/<identifier>/`, WebView2 `%LOCALAPPDATA%\<identifier>\EBWebView`, WKWebView keyed by
  the bundle identifier) **(verify against the Tauri 2 path docs and on each OS)**. A new identifier
  therefore starts with an empty `mounts.json` and empty `localStorage` (theme, language, date format).
- **macOS identifiers** must be reverse-DNS and must not end in `.app` (`app.allmend` is fine)
  **(verify, Tauri config docs)**.
- **Trademark.** The product owner reports their search as clean (2026-11-29). Which registers and
  classes it covered is not recorded yet (Q8). Allmend AG and other Swiss Allmend companies exist
  (company names, other fields; 2026-11-27 decision, "Reconsidered").
- **Domains** (RDAP, 2026-11-29): allmend.app owned; allmendhq.com registered (decision 2026-11-29);
  allmend.dev and most .com variants (getallmend.com, …) unregistered; allmend.com parked for sale.

## 3. Design

### 3.1 Names

| | Name | Note |
|---|---|---|
| Product | **Allmend** | display form (Q1) |
| CLI | `allmend` | `allmend init`, `allmend lint --fix`, `allmend mcp`, … |
| Server | `allmend-server` | decided (product owner, 2026-11-29); readable, and avoids the doubled "dd" of `allmendd`, which is easy to mistype and to misread as a typo |
| Desktop binary | `allmend-app` | the CLI owns `allmend` on `PATH` |
| Vault folder | `.allmend/` | temp marker `.allmend-tmp-` |
| CLI env | `ALLMEND_LOG`, `ALLMEND_KEYRING`, `ALLMEND_EMAIL`, `ALLMEND_PASSWORD` | the app reads `ALLMEND_LOG` too |
| Server env | `ALLMEND_SERVER_CONFIG`, `ALLMEND_SERVER_ACCOUNTS_URL`; compose `ALLMEND_SERVER_PUBLIC_URL`, `_PORT`, `_BIND`, `_SIGNUP`, `_LOG`, `_IMAGE` | prefix follows the binary *(convention)* |
| User config | `$XDG_CONFIG_HOME/allmend/credentials` | as coded today, on every OS |
| Keychain service | `allmend` | |
| Identifier | `app.allmend` | (Q2) |
| MCP | server `allmend`, title `Allmend`, resource `allmend://guide` | clients key permissions by server name (Claude Code `mcp__allmend__*`), so testers re-approve |
| AGENTS.md markers | `<!-- allmend:start -->`, `<!-- allmend:guide-version 12 -->`, `<!-- allmend:end -->` | |
| Image | `allmend-server:<tag>`; compose project `allmend` | |
| Problem type | `urn:allmend:problem:<code>` | product name, not the binary *(convention)* |
| Metrics | `allmend_server.gc.pass.duration`, `allmend_server.gc.vaults`, `allmend_server.gc.purged_vaults`; `service.name = allmend-server` | |

### 3.2 One constant for the vault folder *(convention, E2)*

Today `.mimirbase` is a literal in some 30 production places, and several rules compare it by hand
(`paths/mod.rs:243` lowercases and compares, `fs/mod.rs:346` checks a prefix, `vault/mod.rs:1037`
compares the first segment, `native.rs:90` and `memory.rs:60` check a prefix, `config.rs:478`
compares ignoring case, `storage.ts:72,82` in the web bridge). The rename introduces
`vault_core::vault::VAULT_DIR = ".allmend"` and derives `LOCAL_DIR`, `CONFIG_PATH`, `HISTORY_DIR`,
`SYNC_DIR`, `TEMP_MARKER`, `CASE_RENAME_RECORD` and the search folder from it (`concat!` or
`const_format`-free `const` string building: a `macro_rules!` that expands to string literals, no new
dependency, E6). The JS bridge cannot import a Rust const; it gets the value from the wasm module
(`vault_dir()` export) or, if that costs an async round trip at load, a single TS constant with a
test that compares it to the wasm export *(convention)*. The Tauri shell and the CLI use the Rust
constant. User-facing texts that name the folder are built with `format!` from the constant, so the
error catalogue in Rust stays in step.

### 3.3 AGENTS.md

`GUIDE_START`, `GUIDE_END`, `VERSION_PREFIX` change to the `allmend:` markers and `GUIDE_VERSION`
goes from 11 to 12, with the body renamed (the hash test in `guide.rs` forces the bump). With no
migration, an existing `AGENTS.md` that carries `mimirbase:` markers has, to the new code, no managed
block (`GuideBlock::Missing`): it is left alone and `allmend lint` gives `agents-md-unmanaged`.
Its old text keeps telling agents to run `mimirbase …`. §3.6 gives testers a one-line `sed` for it;
Q3 offers to let the refresh recognise the old markers instead (two constants and one test, the only
"migration" code that would touch a markdown file, written as actor `system` with the usual minimal
write that keeps everything outside the markers byte for byte).

### 3.4 Server

Crate, binary, paths, env, image, compose, telemetry and ids as in §1.1. Without a migration:

- A new server reads only `ALLMEND_SERVER_*`. Proposed (Q4): when any `MIMIRBASED_*` variable is set
  and no `ALLMEND_SERVER_*` one is, it refuses to start with one error line naming the variables to
  rename. Reason: a self-hoster's old `.env` would otherwise start a server on defaults (for example a
  fresh SQLite file instead of their Postgres `ACCOUNTS_URL`), which looks to users like lost accounts.
  This is a check of variable names, not a migration of data.
- The compose project, volume and service change name, so `docker compose up` with the new file
  starts on a **new, empty volume**. deploy/README.md gets a three-line "Coming from mimirbased" note
  (stop the old stack, copy the volume with the busybox command it already shows for backups, start
  the new one). For the product owner's and testers' servers the simpler route is a fresh server: they
  hold test data only (assumption; confirm in Q7).
- Vault data in the store keeps its object layout (`vaults/<id>/…`, no product name in keys). A vault
  synced by a test build holds `.mimirbase/config.toml` as a vault file in its head. A tester who
  renames the folder by hand (§3.6) and syncs pushes `.allmend/config.toml`; the client infers the
  rename from the identical blob hash (spec 04 "Renames and deletes") and the server's head follows.
  `.mimirbase/local/` was never pushed; the server refuses `.allmend/local/` in any letter case.
- Remote MCP over a store-backed vault reads `.allmend/config.toml`; a vault in the store that no
  renamed client has synced yet has none and is opened with defaults until one does **(verify how
  `crates/mimirbased/src/mcp` opens a store vault without a config; if it refuses, that is the
  conservative behaviour and stays)**.
- Postgres `LISTEN allmend_revs`: every instance is upgraded at once (one instance in all current
  setups).

### 3.5 App, web, CLI

- App: `productName`, window title, identifier, binary name, `PRODUCT_NAME`, `index.html`, the demo
  page, the e2e fixture's binary path, the history-state key and DOM ids (no stored data; renaming
  them breaks nothing).
- Web: the OPFS vault and picked folders use `.allmend/` like every other storage (through
  `VAULT_DIR`). A browser vault created by a test build keeps its markdown in OPFS and gets a new
  `.allmend/` on open, like a desktop folder; the guard (Q3) applies there too. The web build's origin
  (where it is served) is not part of this change.
- CLI: name, env vars, credentials folder, keychain service, every message. `allmend help agents`
  and the guide tables are generated from the same source as today.

### 3.6 Manual steps for testers (in the test build 3 notes)

1. Close every Mimirbase program (app, `mimirbase watch`, `mimirbase mcp` under an agent).
2. In each vault folder: `mv .mimirbase .allmend`. Optionally
   `sed -i 's/<!-- mimirbase:/<!-- allmend:/' AGENTS.md` (or skip it: then `allmend lint` reports the
   unmanaged AGENTS.md, and deleting its old block lets `allmend init` add a new one — skip unless Q3
   (b) is chosen).
3. CLI credentials: `mv ~/.config/mimirbase ~/.config/allmend`, or `allmend login <server>` again
   (the keychain entry under the old service is not read; remove it with the OS's keychain tool).
4. Agent configs: replace `mimirbase mcp` with `allmend mcp`, and the `mcp__mimirbase__*`
   permissions with `mcp__allmend__*`; rebind a quick-capture hotkey to `allmend add --gui`.
5. Desktop: uninstall the old package or delete the old AppImage; reopen the vault folders once
   (remembered folders and theme, language and date format start fresh).
6. A self-hosted test server: start a fresh one from the new compose file, or follow deploy/README's
   "Coming from mimirbased".

## 4. Options considered

**Server binary.** (a) `allmend-server` *(decided by the product owner)*; (b) `allmendd`, the Unix
daemon convention the 2026-11-27 decision followed (`mimirbased`), turned down: the doubled d is
easy to mistype and reads as a typo, against the name's own reason (hard to misspell); (c) `allmend
serve` as a CLI subcommand, turned down: the CLI would carry the server's dependencies (sqlx, axum,
object_store) and the image would ship the CLI, against few moving parts (E1).

**Crate names.** Keep `vault-*` internal names *(recommended, convention)*; renaming them to
`allmend-*` buys nothing users see and churns every import and review unit path. The server crate is
renamed because the binary's name is its identity everywhere.

**Old vault folder** (the brief's migration question):

- **M1. Rename only, no migration** *(decided: "no need for migrations, just rename.")*. Least code;
  test-build vaults are renamed by hand (§3.6). Risk: a tester opens an old vault without renaming and
  gets a second, default `.allmend/` (settings and history not used, AGENTS.md stale). Mitigated by
  the guard (Q3 (a)), which refuses and prints the `mv`.
- **M2. Move once, automatically, at open** (turned down on 2026-11-29; kept here as designed in case
  it is needed). Under the vault's old write lock (`.mimirbase/local/write.lock`, so an old process's
  write in flight finishes first), rename the folder with the existing no-replace primitive
  (`platform::rename_no_replace`, `vault-core/src/vault/fs/native.rs:138-165`: `renameat2` /
  `renamex_np` / `MoveFileEx` without replace; atomic on the same filesystem, which a folder inside the
  vault always is). On Windows a file held open in the old folder (an old CLI's lock, a search index
  mapping) makes the rename fail: the vault is refused with "close other Allmend/Mimirbase programs",
  nothing changed. When both folders exist (an old process recreated `.mimirbase/local/` after the
  move, or two devices), move each old file whose new path is free, delete an old file whose new copy
  has identical bytes, leave every differing file where it is, skip derived caches (search index,
  `index.cache`: rebuilt), and report a remaining `.mimirbase/` in the app, the CLI and lint. Invariant:
  every (path, bytes) of the old folder ends at its new path with the same bytes or unchanged at its old
  path; nothing in `.allmend/` is overwritten; a second run changes nothing. AGENTS.md: the refresh
  recognises the old markers and writes the new ones. Per-user folders, `mounts.json` and the keychain
  entry: moved with the same no-replace rule; the keychain entry is copied, read back, then deleted.
  Sync: the moved `config.toml` is pushed as a rename (identical hash); an old-version device then pulls
  the delete of `.mimirbase/config.toml` and can no longer open the vault until upgraded, and the new
  server refuses non-delete writes under `.mimirbase/` with an "upgrade this device" error. Remote MCP
  runs the same move over the store-backed vault. Kept in code until the first public release, then
  removed. Tests: a proptest over generated old/new trees (identical, differing, nested, case variants
  `.Mimirbase`) checking the invariant on the in-memory and the native storage; real-folder tests for
  the atomic rename, a symlinked `.mimirbase` (refused, decision 2026-11-27 paths-through-a-symlink), a
  read-only folder, a held lock; a Windows run with a file held open; sync e2e against the real server
  and SeaweedFS for two devices migrating independently (no conflict), with differing configs (both
  kept), and an old client's push refused; desktop and web e2e opening a legacy fixture vault.
  Estimate: about 5 more hours.
- **M3. Read both for a while** (prefer `.allmend/`, fall back to `.mimirbase/`): turned down. Every
  path rule (`is_local`, `is_vault_dir`, watch-ignore, the server's refusals, the web bridge) would
  carry two names, and one forgotten place would treat `.mimirbase/local/` as an ordinary folder and
  could sync device-local files such as `.mimirbase/local/credentials` (E1, E7).
- **M4. A symlink `.mimirbase` → `.allmend`** for old binaries: turned down; paths through symlinks
  are refused by design (docs/decisions/2026-11-27-paths-through-a-symlink-are-refused.md) and Windows
  symlinks need privileges.
- **M5. Keep the folder `.mimirbase/`** and rename only the product: zero risk, but every user and
  agent would read a second brand in their vault and in AGENTS.md ("don't edit `.mimirbase/local/`")
  forever. Turned down.

**A `mimirbase` shim binary** that forwards to `allmend` for a while: turned down (Q6); nothing is
released, and a shim keeps the old name alive in agent configs.

## 5. Tests and verification

- **Unit and property tests follow the renamed constants**: the existing tests that pin
  `.mimirbase/` paths (`fs/mod.rs:369-378`, `paths/mod.rs:407-421`, `config.rs:553-587`,
  `resolve.rs:298-307`, `vault-core/tests/vaultio/*`, `vault-wasm/src/tests.rs`,
  `vault-wasm/js/test/storage.test.ts`, `app/src-tauri/src/attach.rs:447-478`, `core.rs:1310-1331`,
  `app/src-tauri/tests/core_bridge.rs`) are updated to the new name; this is the rename the decision
  orders, cited in the commit, not a loosened expectation. Letter-case cases (`.Allmend/Local/…`,
  `.ALLMEND`) and the 13-character prefix comment in `fs/mod.rs:338` (`.allmend/local/` is 15) are
  rechecked, since the prefix length changes.
- **The guide:** the hash-to-version test forces `GUIDE_VERSION` 12; the existing refresh property
  (text outside the markers kept byte for byte, CRLF kept) runs on the new markers. A test that an
  `AGENTS.md` with only `mimirbase:` markers is left untouched (M1) or refreshed to `allmend:` markers
  with the outside text identical (Q3 (b)).
- **The guard (Q3 (a)):** real-folder tests in vault-core and the CLI: a folder with `.mimirbase/` and
  no `.allmend/` is refused by `open`, by `init` and by the app's open, with the `mv` hint, and
  nothing is written (the folder's listing is identical before and after); a folder with both opens
  normally; a nested-vault search (`app/src-tauri/src/core.rs:203-230`) finds `.allmend/` only.
- **CLI** (`crates/vault-cli/tests/cli.rs`, `sync_e2e.rs`, `mcp_stdio.rs`, `claims.rs`): the binary is
  `allmend`; `ALLMEND_*` variables work; `MIMIRBASE_*` are ignored; credentials land in
  `$XDG_CONFIG_HOME/allmend/credentials`; the MCP handshake reports `allmend` / `Allmend` and the
  resource `allmend://guide`.
- **Server** (`crates/allmend-server/tests/db/…` against real SQLite and Postgres, as today): process
  tests for the binary name, `ALLMEND_SERVER_CONFIG`, the default config path, the listening line; a
  process test that `MIMIRBASED_CONFIG` set alone refuses to start and logs exactly that one error
  (Q4); push refusal for `.allmend/local/` in every case; the problem type `urn:allmend:problem:`;
  metric and service names in the telemetry test; the cross-vault isolation tests unchanged.
- **Name guard** `make name-check` in `make check`: `git grep -il mimirbase` must list only the
  allow-list (`docs/decisions/`, `docs/DECISIONS.md`, `.agents/HISTORY.md`,
  `.claude/review/{history,ledger,trees}.jsonl`, `docs/proposals/rename-to-allmend.md`, built proposals,
  `crates/vault-wasm/proptest-regressions/`, and the guard's own constant and tests if Q3 (a)/(b)).
  Its own test: a temporary file with the old name makes it fail *(convention)*.
- **e2e:** both suites (web Chromium and WebKit, desktop under tauri-driver) with the renamed binary
  and fixtures; one desktop journey opens a fixture folder that has only `.mimirbase/` and sees the
  guard's message (Q3 (a)).
- **Smoke:** `make smoke` with `allmend-server:local` and the renamed compose file.
- **AppImage:** built and launched; check the file name, the window title, the `.desktop` entry's
  Name and Exec, the icon, and that the config folder is `~/.config/app.allmend/`.
- **Manual, once:** the §3.6 steps on the product owner's real vault copy, then `allmend lint` clean and
  `allmend sync` with no conflict; the keychain entry under `allmend` on macOS and Windows **(verify:
  the CI matrix runs no keychain)**.

## 6. Build steps

Before test build 3 (decision 2026-11-29), as its own step: write it under "In progress" in the work
file, then the review loop, the gate, both e2e suites, smoke and the AppImage. Other agents' work
should be merged first: the rename touches about 190 files and conflicts with any open edit.

| # | Step | Estimate |
|---|---|---|
| 1 | Spec and docs: SPEC, `docs/spec/*`, CLAUDE.md, deploy README, open and accepted proposals, business-model positioning, `.agents/` current state; the amendment line in the 2026-11-29 decision and its `spec`/`tests` fields | 45 min |
| 2 | vault-core: `VAULT_DIR` and the derived constants; every literal replaced; messages built from the constant; search field names; tests updated, case and prefix-length cases rechecked | 1 h 15 min |
| 3 | Guide: markers, `GUIDE_VERSION` 12, body and full guide (`vault-core/src/vault/guide.rs`, `vault-mcp/src/guide.rs`), MCP server name, title and resource URI; tests | 40 min |
| 4 | CLI: `[[bin]]` and clap name, env vars, credentials folder, keychain service, messages; the guard (Q3 (a)) in vault-core's `open`/`init` and the CLI; tests | 1 h |
| 5 | Server: `git mv crates/mimirbased crates/allmend-server`, crate/lib/bin names, env, default paths, telemetry and ids, `LISTEN` channel, problem URN, the old-env refusal (Q4); test-support renames; deploy Dockerfile (moved to `deploy/allmend-server/`), compose, `.env.example`, `allmend-server.toml`, smoke.sh, README note | 1 h 15 min |
| 6 | App: `tauri.conf.json` (name, title, identifier), binary, `product.ts`, `index.html`, demo page, catalogues ×12, history-state key, DOM ids, web bridge constant and its test, e2e fixtures and the legacy-folder journey | 1 h |
| 7 | Build and CI: workspace members, `Cargo.lock` regenerated, Makefile, `release.yml` artifact names, `.claude/review/units.json` paths and `project.json` name, `make name-check` added to the gate | 30 min |
| 8 | Verification: review loop (diff reviews of every renamed unit), `make check`, e2e web and desktop, smoke, AppImage, the §3.6 steps on a copy of the owner's vault; test build 3 notes with §3.6 | 1 h 30 min |
|   | **Total** | **about 8 h** (the earlier 2–3 h estimate in the work file did not count the guard, the name check and verification) |

Brand to-dos for the product owner (not agent work, before going public): register **allmend.dev**
(developer and agent docs, as mimirbase.dev was meant to be) and optionally **getallmend.com**;
allmend.app is the home, allmendhq.com redirects (decision 2026-11-29); decide the Mimirbase domains
(Q9); record the trademark search (Q8); optionally a Swiss lawyer's view on Allmend AG and company-name
law.

## Q. Questions for the user

Already answered on 2026-11-29 (decision 2026-11-29-the-product-is-renamed-to-allmend): server binary
`allmend-server`; no migration; before test build 3; allmend.app home, allmendhq.com redirect,
allmend.com not bought.

1. **How is the name written?** Options: (a) **"Allmend"** everywhere in text, `allmend` for commands,
   folders and ids *(recommended: an ordinary capitalised name, as a German noun is written anyway)*;
   (b) all lower case "allmend" as a wordmark; (c) "AllMend" (reads as "all mend", a different word;
   advised against).
2. **The bundle identifier?** Options: (a) **`app.allmend`** *(recommended: the reverse of the owned
   allmend.app, as `app.mimirbase` was)*; (b) `dev.allmend` (needs allmend.dev first);
   (c) keep `app.mimirbase` so remembered folders and device settings survive (a hidden old name
   forever; advised against).
3. **May a little code know the old folder name, without migrating anything?** Options: (a) **a
   guard**: a folder with `.mimirbase/` and no `.allmend/` is refused with "This vault was made by an
   earlier test build; rename `.mimirbase` to `.allmend` and open it again" (CLI, app, web), instead of
   silently creating a default `.allmend/` next to it *(recommended: about 30 min; reads and writes
   nothing in the old folder; removed before the first public release)*; (b) the guard plus refreshing
   AGENTS.md's old `mimirbase:` markers to `allmend:` (another 15 min; the only write to a markdown
   file); (c) nothing (strictly "just rename": the tester must not open an old vault before the `mv`).
4. **Old environment variables?** Options: (a) **the CLI ignores `MIMIRBASE_*`; the server refuses to
   start when `MIMIRBASED_*` are set and `ALLMEND_SERVER_*` are not**, naming them *(recommended:
   a server must not start on silent defaults)*; (b) both ignore them silently; (c) both still read them
   with a warning until the first release (a small migration; against "just rename").
5. **Desktop device settings and remembered folders reset with the new identifier** (theme, language,
   date format, the folders the app reopens). Options: (a) **accept, and say so in the test build
   notes** *(recommended: nothing in a vault is affected)*; (b) copy the old app config and webview
   folders once at first start (a migration, fragile per OS; against "just rename").
6. **A `mimirbase` command that forwards to `allmend` for a while?** Options: (a) **no** *(recommended:
   nothing is released; testers update their agent configs once)*; (b) yes, until the first release.
7. **Do the product owner or testers run a self-hosted server with data they want to keep?**
   Options: (a) **no, test servers are started fresh** *(recommended assumption; the README note covers
   the volume copy for anyone who does)*; (b) yes: then step 8 includes an upgrade rehearsal (old
   image, data, new compose, accounts still there; +30 min).
8. **Which trademark search was "clean"?** Recommended: record the registers and classes in the
   decision (for example Swissreg, EUIPO/TMview, USPTO; classes 9 and 42), so the publishing pass
   knows what is left; and say whether a lawyer's view on Allmend AG is wanted before going public
   (optional, recommended as cheap insurance in the core Swiss market).
9. **What happens to mimirbasehq.com, mimirbase.app and mimirbase.dev?** Options: (a) **keep them a
   year as redirects to allmend.app, then decide** *(recommended: links and search results from the
   test period keep working; cheap)*; (b) let them lapse at renewal.
10. **allmend.dev and getallmend.com?** Recommended: **register allmend.dev now** (developer and agent
    docs; cheap and unregistered on 2026-11-29); getallmend.com only if wanted for campaigns, since
    allmendhq.com already redirects.

## Q-a. Answers

- 2026-11-29, product owner (through the main session's brief): build the recommended answers, except
  Q3 (c), no old-folder guard and no AGENTS.md marker refresh, and Q4 (b), the old variables are
  neither read nor checked ("a plain rename"); Q6 (a), no `mimirbase` command. Q7 to Q10 are brand
  and ops to-dos, not build steps.

## Built

Built 2026-11-29 as one change (uncommitted at the time of writing), with these conventions:

- `vault_dir!()` in `crates/vault-core/src/lib.rs` is the one literal; `VAULT_DIR` (in `paths`,
  re-exported by `vault`), `LOCAL_DIR`, `TEMP_MARKER`, `CONFIG_PATH`, the history, sync and
  case-rename paths are `concat!`ed from it, and the error texts that name the folder are formatted
  from the constants. The Tauri shell and the CLI use `VAULT_DIR`/`LOCAL_DIR`. The web adapters
  (`crates/vault-wasm/js/src/storage.ts`) keep a TS `VAULT_DIR`, checked against the wasm export
  `vaultDir()` in `js/test/wasm.test.ts`. Doc comments and the agent guide's prose still spell
  `.allmend/` out.
- `make name-check` (`scripts/name-check.sh`, its test `scripts/name-check.test.sh`) looks at text and
  paths of tracked and new unignored files. Allow-list: `docs/decisions/`, `docs/DECISIONS.md`,
  `docs/history.md` and `CHANGELOG*` (if ever present), `.agents/HISTORY.md`, the review loop's
  `ledger.jsonl`, `history.jsonl` and `trees.jsonl`, this proposal, the generated proptest seeds in
  `crates/vault-wasm/proptest-regressions/`, and the script and its test.
- Not built, by the product owner's answers: the old-folder guard, the old-env refusal, the shim; and
  deploy/README's "Coming from mimirbased" note (§3.4) was left out, since no kept self-hosted
  server is known (Q7) and the name check would flag it. Built proposals were renamed too (the brief:
  only history-of-naming text keeps the old name). The broken decision links
  `2026-11-26-…snapshots…` and `2026-11-27-…verify…` in the spec now name the files as they are
  (`vaultd-…`).
