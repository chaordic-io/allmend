---
title: Phase 1 — local core (vault-core, CLI, stdio MCP, desktop app)
status: building
date: 2026-11-25
area: [format, ux]
decisions: [docs/decisions/2026-11-25-placeholder-product-name-until-before-the-first-public-relea.md, docs/decisions/2026-11-25-changes-feed-with-local-history-in-phase-1.md, docs/decisions/2026-11-25-proprietary-for-now-unsigned-builds-in-phase-1.md]
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about third-party behaviour marked **(verify)** must be
> checked against the primary source before the step that implements them. The spec and
> `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"I want to create an app that: works on web, mobile (android and iOS) and desktop, works offline and
online, is Markdown Native, provides ways for agents to work both with markdown files as is, or via MCP."
(product owner, 2026-11-25). Phase 1 as ordered in docs/SPEC.md section 7: "Local core: vault-core
(format, index, query), CLI, stdio MCP, desktop app against a local folder."

## Summary

- A Cargo workspace with four crates:
  - `vault-core`: format, ids, recurrence, projects, query, index, ops, capture, lint, local history;
  - `vault-mcp`: stdio MCP server;
  - `vault-cli`: the `allmend` binary;
  - `app/src-tauri`: the desktop shell.

  Plus `app/`, a React + TypeScript + CodeMirror 6 UI.
- **The format layer is lossless.** Files are parsed into blocks that keep their source spans, and
  every change is a span replacement. Unchanged bytes are never rewritten (E12, CLAUDE.md "Minimal
  writes"). Property tests pin two things: parsing then writing returns the same bytes, and editing one
  task changes only that task's lines.
- **The index is in memory** (superseded SQLite design: docs/decisions/2026-11-25-clients-index-in-memory-and-keep-local-history-as-files-with.md), cached in `.allmend/local/`. It is rebuilt from the
  files at any time and updated incrementally by content hash. A file watcher picks up external
  edits, including from agents.
- **Safe concurrent writers without a server.** The app, CLI, MCP and external editors all write to
  the same folder. Every core write is: read, check the content hash, edit, write a temp file,
  atomically rename. If the file changed in between, the write retries against the new content.
- **Attribution and local history from day one.** Each write records its actor (`app`, `cli`,
  `agent:<MCP client name>`, or `external`) in `.allmend/local/history.sqlite`. This powers a first
  Changes feed, with undo for changes the file has not moved past (Q2).
- **The gate gets its real Rust and TypeScript steps** in step 1. Each new directory gets its review
  units in the step that creates it.
- **Order:** the format comes first, because everything depends on it. Then index and query, CLI and
  MCP (agents can use the product here, before any UI), then the desktop app.
  Effort: about 15–20 sessions.

## Assumptions

None open beyond §Q. The format, project, recurrence and role rules are settled
(`discipline decisions list --area format`).

## Purpose fit

Moves the success measures "agent sessions leave the vault lint-clean" (CLI, MCP and `allmend lint`
exist at the end of step 6) and "no edit is ever lost" (lossless writes and CAS writes, before sync
exists). It starts the product owner's daily use: the desktop app on their Linux machine. It crosses
no non-goal.

## 1. Current state

- No code. The design is in docs/spec/01–06, and the decisions are in docs/decisions/.
- The gate (`Makefile`) runs `discipline check` only. `.claude/review/units.json` has the
  `dependencies` and `infra` units.

## 2. Requirements and sources

- Vault format: docs/spec/01-vault-format.md. Queries: 02. MCP and CLI: 03. UX: 06 (phase 1 subset in §3.6).
- MCP specification, stdio transport, tools and `clientInfo` in `initialize`: modelcontextprotocol.io/specification **(verify)** the current revision.
- Rust MCP SDK `rmcp` (the official modelcontextprotocol/rust-sdk) **(verify)**: stdio server support and maturity.
- SQLite FTS5, available through rusqlite's `bundled` feature **(verify)**.
- Tauri 2: desktop bundling (AppImage, deb, rpm, dmg, msi), global-shortcut plugin, fs access **(verify)**. WebDriver end-to-end testing through `tauri-driver` works on Linux and Windows but **not on macOS** **(verify)**.
- Unicode NFC normalisation (`unicode-normalization` crate). Windows reserved file names: Microsoft "Naming Files, Paths, and Namespaces" **(verify)**.

## 3. Design

### 3.1 Workspace layout *(convention)*

```
Cargo.toml                 # workspace
crates/vault-core/         # lib; no tokio. IO behind traits (Fs, Clock, IdGen)
crates/vault-mcp/          # lib; rmcp + tokio; MCP tools as thin wrappers over vault-core ops
crates/vault-cli/          # bin `allmend`; clap; `allmend mcp` runs vault-mcp on stdio
app/                       # Vite + React + TS + CodeMirror 6; app/src/i18n/locales/*.json
app/src-tauri/             # Tauri 2 shell; commands call vault-core; watcher thread
```

### 3.2 vault-core modules

| Module | Responsibility | Pure? |
|--------|----------------|-------|
| `paths` | portable-path validation, NFC normalisation, `/` separators | yes |
| `format` | lossless block parser: frontmatter, headings, fenced code (tasks inside are ignored), list items, task items with subtree, tokens, tags, links, `query` blocks; writer as span edits | yes |
| `ids` | `t-`/`n-` ids, uniqueness, duplicate repair | yes (IdGen injected) |
| `recurrence` | `@every` rules, next date, from-completion `!` | yes |
| `project` | project resolution: token, then location, then none; sub-projects | yes |
| `query` | the 02 filter language: parser and evaluator, compiled to SQL over the index | parser pure |
| `index` | SQLite schema (notes, tasks, tokens, links, FTS5), incremental by content hash, schema version and full rebuild | IO |
| `ops` | create, update, complete (with recurrence), move, promote to note, add `@project`, set fields; each returns span edits | yes |
| `vault` | open/init (config.toml, AGENTS.md), CAS write (hash check, temp + rename), actor | IO |
| `capture` | English natural-language parsing into tokens ("tomorrow 3pm p1 #work every friday"); per-locale grammar as data | yes |
| `lint` | 01 "Validation"; `--fix` writes canonical forms | yes |
| `history` | local change log: actor, path, before/after hash, blobs; undo | IO |

- **Markdown parsing** *(technical decision in step 2)*: pulldown-cmark with source offsets finds the
  block structure (lists, code blocks, headings) and inline links and tags. A small hand-written
  parser handles the task line itself (checkbox, tokens). Rendering is not done in Rust: the UI
  renders with CodeMirror.
- **Dates:** the `jiff` crate for floating dates and timezones **(verify)** maturity, against `chrono` as the alternative.
- **Frontmatter:** read with `yaml-rust2` (or `saphyr`) **(verify)**. Writes (adding `id`, `key`) are
  text insertions, so formatting and comments survive.
- **Ids are added lazily** (01): ops add an `@id` when they touch a task. The indexer never writes
  files, except to create recurrence instances (the idempotency rule) and repair duplicate ids, and
  those writes are attributed to the actor `system`.

### 3.3 Concurrency and the watcher

- One writer path: `vault::write(path, expected_hash, edits, actor)`. A hash mismatch makes it
  re-read, re-apply the ops (not the span edits) and retry, up to 3 times, then fail with a conflict
  error (MCP returns the current revision and content).
- Watcher: the `notify` crate with debouncing. It handles editors that save via rename. An external
  change is recorded in history with actor `external`, then reindexed. The app's own writes are
  recognised by hash and not reported as external.
- Several processes (app, CLI, MCP) coordinate through SQLite's own locking on the index and history
  databases. File writes rely on CAS, not locks.

### 3.4 CLI and MCP

- CLI commands from 03 that don't need a server: `init`, `add`, `ls`, `show`, `done`, `edit`, `search`,
  `lint [--fix]`, `mcp`, and `project new`. All read commands take `--json`.
- MCP tools from 03 except `list_vaults` beyond the local vault. Remote transport and tokens are
  phase 2. The actor is `agent:<clientInfo.name>`.

### 3.5 History and Changes feed (if Q2 is yes)

Each write stores a before and after blob in `.allmend/local/history.sqlite`. The feed groups entries
by actor and time window. Undo restores the before-blob if the file still has the after-hash.
Otherwise it says the file has moved on and shows the diff; the 3-way merge comes in phase 2.
Retention follows docs/decisions/2026-11-25-merge-winner-rules-and-history-retention.md.

### 3.6 Desktop app, phase 1 subset

- Sidebar: Capture, Inbox, Today, Upcoming, Views, Projects, Notes, Changes.
- Task rows and keyboard shortcuts as in 06. Task detail, triage (`p`), promote to note.
- Editor: CodeMirror 6 live preview, clickable checkboxes, token chips, `[[` autocomplete, backlinks
  panel, live `query` blocks.
- Quick capture: in-app `q`, plus a global hotkey through Tauri's global-shortcut plugin, with the
  Wayland fallback from 06.
- All UI text in all 12 locales from the start, through ICU messages (FormatJS / react-intl
  **(verify)**). Translations are written per market (CLAUDE.md), by an agent in a separate pass per
  locale, then reviewed.
- Packaging for Linux, macOS and Windows built in CI. Signing and notarisation are deferred until
  there is a release (needs certificates, Q3).

## 4. Options considered

- **Full CommonMark AST with re-serialisation (e.g. comrak):** turned down. Re-serialising
  reformats untouched text, which breaks minimal writes (E12).
- **A tree-sitter markdown grammar:** gives precise spans, but adds a C dependency and a second
  grammar to keep in step. pulldown-cmark offsets are enough.
- **A daemon owning the vault (app, CLI and MCP all talk to it):** one writer is simpler to reason
  about, but agents editing files directly still bypass it, so CAS writes are needed anyway. Turned
  down as an extra moving part (S2).
- **TypeScript parser in the UI for live preview:** turned down by E12. The UI asks the core (via
  Tauri commands) for the parsed structure of the open note.

## 5. Tests and verification

- **Property tests (proptest)** over generated markdown:
  - parsing then writing gives back the same bytes;
  - an op changes only its task's lines;
  - tokens are preserved;
  - id repair is idempotent;
  - the query parser round-trips;
  - the recurrence next date is always after its base.
- **Fuzzing (cargo-fuzz):** the parser and the query parser never panic. Short smoke runs go in the gate, long runs are a slow suite.
- **Golden files:** a corpus of vault notes (CRLF, frontmatter, nested lists, tasks in code blocks,
  unicode paths) with expected index rows and lint output. These pin the published format for the
  contracts lens.
- **Concurrency:** many writers (threads and a second process) plus an external editor on the same
  file. Every edit ends up in the file or in a reported conflict, never silently lost (E13).
- **MCP:** an integration test drives `allmend mcp` over stdio with a real client (rmcp client) through
  every tool.
- **UI:** Vitest for components and logic. Playwright end-to-end through `tauri-driver` on Linux and
  Windows. macOS end-to-end is a gap until WebDriver support exists **(verify)**; a manual check
  covers it for now.
- **i18n completeness test:** every key in every locale, ICU syntax valid, no ß in de-CH.
- **Spec rules:** as an area is built, its text moves from `docs/spec/0x` into `docs/SPEC.md` section 3.x
  with rule IDs, and the tests name them *(convention: discipline checks rule IDs only in docs/SPEC.md)*.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Cargo workspace, `vault-core` skeleton, gate Rust steps (fmt, clippy `-D warnings`, test, llvm-cov thresholds, audit, deny, jscpd), review units, decision on the markdown parsing approach | 1 session |
| 2 | `paths`, `format` (lossless parser and writer), `ids`; property and golden tests; SPEC §3.1 rules with IDs | 3 sessions |
| 3 | `recurrence`, `project`, `ops`, `lint` | 2 sessions |
| 4 | `index` (SQLite, FTS5, incremental), `query` (02) | 2 sessions |
| 5 | `vault` (init, AGENTS.md, CAS writes, watcher), `history`; concurrency tests | 2 sessions |
| 6 | `vault-cli` and `vault-mcp` (stdio); MCP integration test. **Agents can use the product from here.** Review loop | 2 sessions |
| 7 | `capture` (English) | 1 session |
| 8 | `app/` scaffold (Vite, React, Tauri 2, i18n, gate TS steps), task views, triage, capture, global hotkey | 3 sessions |
| 9 | Editor (CodeMirror live preview, chips, autocomplete, backlinks, query blocks), Changes feed | 3 sessions |
| 10 | Translations for 11 locales; packaging in CI for three OSes; end-to-end suite; review loop; phase report | 2 sessions |

## Q. Questions for the user

1. **Product name now or later?** It fixes the binary names (`vault`, `vaultd`), the `.vault/` folder
   and the app ID. Options:
   - (a) keep the placeholders until before the first public release, since renaming is cheap until
     then *(recommended)*;
   - (b) decide now.
   Answered 2026-11-27, renamed 2026-11-29: the product is Allmend (`allmend`, `allmend-server`,
   `.allmend/`, `app.allmend`; docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md).
2. **A Changes feed with local history in phase 1?** Agents arrive in step 6, so seeing and undoing
   what they did matters from then on. Options:
   - (a) yes: local history plus a feed, with undo while the file hasn't moved on *(recommended)*;
   - (b) defer the feed to phase 2 and keep only the history log.
3. **Licence and distribution.** This affects which dependency licences are acceptable and whether
   we need signing certificates. Options:
   - (a) proprietary for now, decided before the first release; unsigned builds for your own use in
     phase 1 *(recommended)*;
   - (b) open source now (say which licence; AGPL for the server and Apache-2.0 for the clients is a
     common split);
   - (c) proprietary, with signed releases from phase 1 (Apple Developer and Windows code-signing
     certificates).

## Q-a. Answers

"Product name: let's keep a placeholder. Otherwise, lets take your suggestions." (product owner, 2026-11-25)

1. (a) Placeholders until before the first public release.
2. (a) Changes feed with local history in phase 1.
3. (a) Proprietary for now; unsigned builds in phase 1.

## Built

- Step 1 (2026-11-25):
  - cargo-deny's advisories check (RustSec) replaces a separate cargo-audit, to keep one tool *(convention)*.
  - The coverage floor is 90% of lines (`COVERAGE_MIN` in the Makefile) *(convention)*.
  - Workspace lints: clippy pedantic, `unsafe_code` forbidden, `unwrap`/`expect` warned (and so denied in the gate) *(convention)*.
  - jscpd warns "analyzed no files" while every Rust file is smaller than its minimum clone size; this clears as code lands.

