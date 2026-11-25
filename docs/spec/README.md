# Spec overview

Working name: **the app** (binary names below use `vault` / `vaultd` as placeholders).

A markdown-native task manager and notebook: Todoist-style task management and
Obsidian-style linked notes over the same plain markdown files. It works on web,
iOS, Android and desktop, works offline, and is built so that agents can work on it
either by editing the files directly or through MCP.

## Principles

1. **Files are the source of truth.** A vault is a folder of `.md` files. Anything the
   app shows can be rebuilt from those files. Indexes and caches are disposable.
2. **The file format is the contract.** The app, the CLI, the MCP server and agents
   that edit files all follow one spec ([01-vault-format.md](01-vault-format.md)).
   If something is not in the files, no agent can see it.
3. **Offline first.** Every client keeps a full local copy and works without a network.
   Sync is a background concern.
4. **Never lose an edit.** Merges keep both versions when they cannot be reconciled.
   History is kept on the server, and every change records who made it.
5. **Agents are first-class but reviewable.** Agent changes are attributed, visible in
   a feed, and can be undone one change at a time.
6. **One core, many shells.** A single Rust core (parser, index, query, merge, sync
   client, MCP) is used natively on desktop, mobile and server, and as WASM on the web.

## Documents

| # | Doc | Covers |
|---|-----|--------|
| 01 | [Vault format](01-vault-format.md) | Layout, notes, task syntax, IDs, recurrence, links, `AGENTS.md` |
| 02 | [Queries and views](02-queries.md) | Filter language shared by the UI, CLI and MCP; saved views as files |
| 03 | [Agents: MCP and CLI](03-agents-mcp-cli.md) | MCP tools, CLI verbs, attribution, agent tokens |
| 04 | [Sync](04-sync.md) | Revisions, per-file compare-and-swap, task-aware merge, conflicts, history |
| 05 | [Server, storage, hosting, sharing](05-server.md) | `vaultd`, local disk/S3 blobs, SQLite/Postgres, auth, vault roles, SaaS vs self-host |
| 06 | [UX](06-ux.md) | Information architecture, capture, task and note views, sharing, agent feed |

## Decisions so far

| Decision | Choice | Why |
|----------|--------|-----|
| Obsidian compatibility | **Not a goal** | Lets us design the syntax for humans and agents instead of inheriting emoji metadata |
| Task metadata syntax | TaskPaper-style `@key(value)` tokens | Easy to type, easy for agents to write correctly, simple to parse |
| Projects | A project is a note (`type: project`) or a folder whose `index.md` is one. A vault is a workspace and sharing boundary, not a project | Membership: an explicit `@project(key)` token, else location, else Inbox. Tasks always live in a file, but the UI only asks for a project |
| Visibility | Everything in a vault is visible to everyone with access to it. There are no private tasks or files inside a shared vault, and no references across vaults | Keeps the access model simple and predictable. Put private work in a personal vault |
| Source of truth | Markdown files | Agents can work on the raw files; no hidden state |
| Sync model | Server-ordered revisions, per-file CAS, client-side 3-way merge that understands tasks | Works when agents edit files directly, which a CRDT-as-source design cannot handle |
| Collaboration | Shared vaults with vault-level roles | Per-file ACLs leak through links, backlinks and queries anyway |
| Hosting | One server binary for both self-hosting and SaaS | One code path; SaaS is multi-tenant config |
| Blob storage | Pluggable: local disk or S3-compatible | As requested; blobs are content-addressed and immutable, so S3 semantics are fine |
| Metadata storage | SQLite (self-host default) or Postgres (SaaS) | The change log needs transactional ordering, which object storage is bad at |
| End-to-end encryption | Not in v1 | Server-side index, remote MCP and server agents need plaintext; self-host covers the privacy case |
| Client stack | Rust core + Tauri 2 (desktop, iOS, Android) + web build; TS UI with CodeMirror 6 | Shared core everywhere. Risk: Tauri mobile maturity, with Capacitor as the fallback |
| Desktop platforms | **Linux, macOS and Windows** as first-class targets | Tauri 2 covers all three. Its webview differs per OS (WebKitGTK on Linux, WKWebView on macOS, WebView2 on Windows), so CI runs UI tests on all three |

## Phases

1. **Local core:** format parser, indexer, query engine, CLI, stdio MCP, desktop app
   against a local folder. Usable by one person with agents from day one.
2. **Sync server:** `vaultd` with fs/S3 + SQLite, device and agent tokens, web client
   (OPFS), history, agent change feed.
3. **Mobile:** iOS and Android shells, quick capture, widgets, local notifications.
4. **Sharing:** members, roles, `@assign`, multi-vault Today, Postgres, SaaS deploy.
5. **Later:** live co-editing sessions, comments, calendar feeds, E2EE vaults.

## Open questions

- Product name.
- Comments on tasks in shared vaults: inline in the file (indented, attributed lines)
  or out-of-band? Leaning inline, to stay markdown-native.
- Reminders: should SaaS send push notifications, or are local notifications enough for v1?
- Attachment size limits and quotas (SaaS pricing).
- Calendar integration: an ICS feed of due tasks is cheap; two-way sync is not.
