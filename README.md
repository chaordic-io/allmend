# Allmend

**A shared workspace for you and your agents, one that works the way you already do.**
In plain files you own.

Allmend is a notebook and task list for you and your AI agents, kept as plain markdown files on your
own computer. It's open source and runs on Linux, macOS and Windows.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/today-dark.webp">
  <img alt="Allmend's Today view: the day's tasks, with projects in the sidebar" src="docs/images/today-light.webp">
</picture>

<p align="center"><a href="https://allmend.app"><img alt="Watch the one-minute teaser on allmend.app" src="docs/images/teaser-poster.webp" width="720"></a></p>

## What it is

Most agent tools ask you to work the agent's way: in a chat window, a terminal or a dashboard of runs.
Allmend turns that around. You keep notes and tasks the way you already do (fast capture, projects, a
proper editor), and your AI agents come to where you work. You delegate to one the way you would to a
colleague: assign it a task with the notes it needs. It claims the task, does the work, and when a
decision is yours it asks you as a task; you tick your answer. Every change shows who made it, you
or an agent, and anything can be undone. Everything stays plain markdown files on your own computer.

- **Your files.** A vault is a folder of `.md` files. Open it in any editor, put it under git, back it
  up however you like. The app's index and search are rebuilt from the files; nothing you see lives
  only in a database.
- **Notes and tasks in one place.** A task is a checkbox line in any note, with a due date, priority,
  assignee or recurrence written as short tokens. Notes and tasks link to each other with
  `[[links]]`, which you never have to type: Ctrl/Cmd+K (or the Link button) finds the note or task
  to link to, a link reads as a chip showing what it points at (a task's chip shows whether it is
  done), and pausing on one shows a preview. Typing `/` at the start of a line offers headings,
  lists, tasks, tables, diagrams and links.
- **Agents as colleagues.** Assign a task to `agent:claude`. The agent claims it, so no other agent
  or instance takes it too, marks what it waits on, and hands you a decision as a task with options.
  You tick your choice and complete the question; the agent reads your answer and carries on.
- **Who did what.** The Changes feed lists every change by author (you, an agent, or an edit from
  outside the app), and any change can be undone from there. The Agents page shows, for each agent,
  what it is working on, what waits on your decision, which claims went stale and what it has been
  given; you can filter the Changes feed to one agent, and a note says who edited it last.
- **Nothing is lost.** When two edits clash and can't be merged, both versions are kept.

## A look around

| | |
|---|---|
| ![A project with subtasks, priorities and progress](docs/images/project.webp) | ![A note with a table edited in place](docs/images/note-table.webp) |
| A project: subtasks, priorities and progress. | A note with a table edited in place. |
| ![The Agents page](docs/images/agents.webp) | ![The Changes feed](docs/images/changes.webp) |
| The Agents page: what each agent did, what waits on you, its track record. | Changes: every change by author; any of them can be undone. |

The screenshots show a made-up demo vault.

## What's in the first release

Version 0.2.0; the release notes of [0.2.0](docs/release-notes/0.2.0.md), [0.1.6](docs/release-notes/0.1.6.md), [0.1.5](docs/release-notes/0.1.5.md), [0.1.4](docs/release-notes/0.1.4.md), [0.1.3](docs/release-notes/0.1.3.md), [0.1.2](docs/release-notes/0.1.2.md) and [0.1.1](docs/release-notes/0.1.1.md) say what changed, and [0.1.0's](docs/release-notes/0.1.0.md) list what's in it and what isn't.

- **Desktop app** for Linux (AppImage, deb, rpm). Windows (msi) and macOS (dmg) builds come from CI.
  The macOS app is signed ad hoc (not notarized) and the others are not signed yet, so macOS and
  Windows ask once before it opens ([If Allmend doesn't start](docs/help/if-allmend-doesnt-start.md)).
  Every build is installed and started on a clean machine before it is kept; Linux gets the most testing. Every desktop build ships the
  `allmend` CLI and keeps a copy of it in a fixed folder for you (on Linux
  `~/.local/share/allmend/bin/allmend`), so an agent's setup can point there. Static Linux builds of the CLI, with checksums, come from CI for containers.
- **Notes:** a live-preview markdown editor with a formatting toolbar, tables edited as a grid in
  place (a size picker, rows and columns added and moved from handles and menus, tables pasted from
  a spreadsheet or a web page), list items made into tasks in one step ("Make into tasks"), code blocks with
  syntax highlighting, Mermaid diagrams (C4 architecture diagrams included), formulas (`$…$` and `$$…$$`; a price such as `$20–$30`
  stays text), find and replace, attachments (inline images, PDF previews), a notes tree with
  folders and files, and print or save as PDF. An outline of the note's headings beside it; a
  note embedded in another with `![[Note]]` (read-only, with a button to open it); templates with
  `{{title}}` and `{{date}}` filled in; today's note (Ctrl/Cmd+Shift+D), by default under
  `daily/`; bookmarks kept in a plain `Bookmarks.md`; and tabs, with two notes (or the same note
  twice) side by side.
- **Tasks:** Inbox, Today, Upcoming (drag a task onto a day to reschedule it) and Projects; a checkbox
  for done (or cancelled) plus your own in-between statuses (In progress, Blocked and Waiting to
  start with), three priorities, subtasks, blockers,
  recurring tasks, assignees; saved views written as query blocks in notes.
- **Procedures:** mark any note as a procedure (a checklist, with `{{inputs}}` and decision
  points whose options lead to `##` sections) and start it as a run: one task with the steps as
  subtasks, the inputs filled in. Completing a decision asks which option was chosen and adds that
  branch's steps to the run; each run shows how far along it is and what it waits on. Agents do the
  same with `allmend run` and `allmend done --option`, or through MCP.
- **Quick capture** with natural-language dates ("Call Bob tomorrow 3pm #work p1") from a global
  hotkey in the app or `allmend add` in a terminal. Date phrases are read in English for now. On
  Linux the global hotkey works under X11 only; under Wayland, bind a desktop shortcut to
  `allmend add --gui`, which opens the app's quick capture (starting the app if it isn't running).
- **Ranked full-text search** across your vaults, the text of your PDFs included: read in the
  background, page by page, and found with the page it is on (scanned PDFs without text, and
  encrypted ones, are not read).
- **Insights:** a note's local graph beside it (the notes it links to and that link to it, and its
  tasks; navigable with the keyboard and listed as text), and an Insights page with the
  vault's link graph (grouped by folder above 2,000 notes, a folder opening on a click), note
  health (broken links, orphans, the most linked notes, notes untouched for months), task stats
  (open, overdue, done per day, for the vault or a project) and what each person and agent did
  (changes, tasks created, completed, reopened, claimed, and changes someone else undid). A
  ```` ```stats ```` block shows the same numbers in a note; agents read them through MCP
  (`vault_stats`, `get_graph`) and `allmend stats` / `allmend graph`.
- **History and undo:** every write records who made it; undo any change in the app or with
  `allmend undo`. Each note has a History panel to view, compare and restore its versions (as far
  as history keeps them: every change for 30 days by default, then one version a day), and
  "Recently deleted" brings back a deleted note. "Undo all since…" in the Changes feed (or
  `allmend undo --since`) undoes everything one agent did since a given time, keeping everyone
  else's later edits and listing what it couldn't undo.
- **Twelve languages:** English (US and UK), German (Germany and Switzerland), French, Italian,
  Spanish, Dutch, Swedish, Danish, Norwegian Bokmål and Finnish, with light and dark themes.
- **The `allmend` CLI:** add, list, show, complete, edit, claim and release tasks; show, write,
  append to, edit, rename, move and delete notes (a new one from a template with `--template`),
  today's note with `allmend daily`; procedures (`allmend procedures`, `allmend run`, `allmend
  procedure mark`); projects, folders, files and attachments; search,
  lint, history and undo; insights (`allmend stats`, `allmend graph --json`); a note's versions (`allmend note history`, `note show --at`,
  `note restore`, `note deleted`).
- **Connect an agent** (desktop app, Settings → Agents): pick the agent app and Allmend sets it up
  with one button, after showing you the change: it runs the app's own command (Claude Code, Gemini
  CLI, OpenClaw) or adds one entry to its config file, keeping the rest of the file and a backup
  (GitHub Copilot for the CLI and VS Code, Codex CLI on Linux and macOS, Claude Desktop, Cursor,
  Hermes Agent, Goose).
  You name the agent and choose whether it can edit or only read; Undo and Disconnect remove only
  what Allmend added. **Use in your sandbox** gives the three steps for an agent in a container or VM
  you already use: the `allmend` program, mounting only the vault, and the agent's MCP line; what
  the agent can see is up to how you run that sandbox; **Check connection** then runs `allmend check`
  in the sandbox and shows whether it sees the same vault, whether its changes reach the app, whether
  the write lock is shared and whether the files are yours. **Copy setup** covers any other MCP client. A live check shows when the agent's first call
  arrives. "Use `allmend` in my terminal" puts the CLI on your `PATH`, with Undo. A connected agent
  is added to the vault's list of people at once, under its app's name.
- **Assign from a list.** A task's Assignees field autocompletes from the vault's people and
  agents ("Sam Meier", "Claude Code (agent)"); typing a new name offers to add them as a
  collaborator. A local vault keeps its collaborators in `.allmend/members.json`, a plain file that
  travels with the vault; they are names to assign to and get no access. Settings → People edits
  them, `allmend people` lists and changes them, and agents ask MCP `list_people` whom they can
  hand work to. `@agent:claude` in quick capture assigns the agent.
- **The Agents page** (in the sidebar's Tasks tab): one card per agent with its mark on a colour,
  when it was last used on this computer, Working on, Waiting on you (with the count on the sidebar
  item), Stale (with Release claim) and Assigned, and its claim mode. Its display name and colour
  are kept in the vault's `config.toml` (`[agents.<name>] label`, `color`), so every device shows
  the same.
- **Give this to an agent** (a task's "…" menu and its details): pick the agent and see the
  context it will get: the task, what you attached and wrote for the agent, and links found by
  fixed rules in your vault (what the task links to, its blockers, its project, related notes),
  each with why it is there. Notes go as links, never copied in: the agent opens the ones it needs.
  Pin, remove or attach notes and tasks, or add a note for the agent in your own words. Give assigns
  the task and writes your choice under it as a `Context:` list, then shows a prompt to paste into
  the agent (and, for Claude Code, the terminal line that starts it). An empty Agents page offers three starter tasks for an agent to
  try, added only when you click.
- **MCP for agents:** `allmend mcp` serves a vault over stdio to a local agent (Claude Code or any
  other MCP client), with tools to query, create, update, claim, release and complete tasks,
  to read and edit notes, and to read the link graph and stats. A read-only mode offers only the
  read tools.
- **A web build** of the app, running the same core in the browser as WebAssembly, on a folder you
  pick (Chromium-based browsers) or in the browser's own storage.

### Also in the repository, not part of the first release

A sync server, `allmend-server` (accounts, device and agent tokens, an S3-compatible vault store,
remote MCP). Today only the CLI can sync with it (`allmend login`, `clone`, `sync`, `watch`); the
desktop and web apps can't yet. It becomes part of a release with app sync (below).

## Where it's going

Planned, in roughly this order. None of it is in the first release.

1. **App sync:** the desktop and web apps sign in to a sync server and keep vaults in sync.
2. **Notifications:** reminders, due and overdue tasks, and work assigned to you or waiting on you,
   on desktop, web and mobile.
3. **Mobile:** iOS and Android apps with quick capture and widgets.
4. **Sharing:** vaults shared with a team, with members and roles. The one-liner then becomes:
   *where you, your team and your agents get work done together, in files you own.* A hosted
   service run by us, next to self-hosting, comes with it.
5. **Approvals:** when an agent needs to act on the outside world (deploy, send, pay), it asks, you
   approve, and the action is carried out with credentials the agent never sees. The gateway that
   does this will live in its own repository.

Under consideration: a calendar view and calendar sync, a web clipper, live co-editing and
end-to-end encrypted vaults.

## For developers

### Architecture

- **`crates/vault-core`** (Rust) is the one implementation of the vault format: parsing and lossless
  writing, the index, queries, the three-way merge, the sync client and history. Pure logic, with IO
  behind traits. Nothing else parses vault markdown.
- **`crates/vault-cli`** is the `allmend` CLI; **`crates/vault-mcp`** the MCP server it runs.
- **`crates/allmend-server`** is the sync server (axum), with remote MCP and OAuth.
- **`app/`** is the UI (React and TypeScript) with **`app/src-tauri/`**, the Tauri 2 desktop shell.
  **`crates/vault-wasm`** builds the core as WebAssembly for the web build.

The specification is [`docs/SPEC.md`](docs/SPEC.md), with the detailed design in
[`docs/spec/`](docs/spec/). Every decision, with the alternatives turned down, is a file in
[`docs/decisions/`](docs/decisions/); new features start as proposals in
[`docs/proposals/`](docs/proposals/).

### Build from source

Every tool version is pinned in `mise.toml`. Install [mise](https://mise.jdx.dev/) (on Arch
and macOS `make setup` does it for you), then `make setup` installs the rest in one go: the pinned
tools, the Rust components and targets, the system libraries Tauri 2 needs (apt, dnf or pacman,
through sudo), the npm packages, the Playwright browsers and tauri-driver. Every build target checks
first: it lists what is missing with the command that installs it, and asks to install it. The tests also need Docker or Podman (they run the
server against a real S3-compatible store in a container), which you install yourself.

```sh
make setup            # everything building and testing needs (asks for sudo for system packages)
make check            # the full gate: fmt, clippy, coverage floors, cargo-deny, the app's checks
make test             # the Rust tests without coverage
make app-e2e-desktop  # end-to-end journeys against the desktop app
make app-e2e-web      # end-to-end journeys against the web build (Chromium, WebKit)
make bundles          # desktop bundles: deb, rpm, AppImage on Linux (unsigned); app, dmg on macOS (ad-hoc signed)
make bundle-smoke     # Linux: install and start them on clean Ubuntu, Debian, Fedora and Arch images;
                      # macOS: check the signature and architectures, start the app from the dmg
make image smoke      # the server's container image and its self-hosting smoke test
```

### How agents use a vault

- **`AGENTS.md`:** `allmend init` writes one into the vault. Allmend keeps only the block between its
  markers up to date; whatever you write outside it is yours. `allmend help agents` prints the full
  guide, which is also the MCP resource `allmend://guide`.
- **MCP:** `allmend mcp --vault <path>` locally (the sync server also serves `/mcp` for remote
  agents; it isn't part of the first release). Add
  `--as agent:<name>` to name the agent every write is attributed to (otherwise it is the name the
  agent's client gives itself); `allmend mcp` also notes when each agent was last seen, in the
  vault's device-local `.allmend/local/agents/`, which never syncs.
- **CLI or plain files:** agents can run `allmend` commands, or edit the markdown directly and check
  it with `allmend lint`. An agent without MCP reads and writes notes with `allmend note show`,
  `write --if-rev <rev>` (refused when the note changed since), `append`, `edit --replace … --with …`,
  `rename`, `move` and `delete`, each with `--as agent:<name>` so history names it; `allmend add`,
  `done`, `edit`, `claim` and `release` take `--as agent:<name>` too. An agent can take its own
  changes back (`allmend undo --since <time> --as agent:<name>`, or MCP `undo`) and restore a
  version over its own changes, never anyone else's.
  `allmend watch --as agent:<name>` attributes outside edits to that agent.
- **A task's context:** the MCP tool `get_task_context` and `allmend context <id>` give an agent
  the task and the person's notes for it as text, and links to what may matter, each with its
  reason (`exclude` leaves out what the person removed); the agent opens the links it needs.
  `allmend edit <id> --context <link>` attaches to the task's `Context:` list.

### The format in brief

A vault is a folder of markdown notes, plus `.allmend/` for its config and local data. A task is a
list item with a checkbox and optional `@key(value)` tokens:

```markdown
- [ ] Draft copy for [[Landing page]] #writing @status(In progress) @due(2026-11-28) @p(high) @id(t-8f2k)
- [ ] Book venue @assign(agent:claude) @blocked-by(t-8f2k) @id(t-c3d4)
```

`[x]` is done and `[-]` cancelled. Unknown tokens are kept and can be queried, and a change rewrites
only the lines it changes. The full format is in
[`docs/spec/01-vault-format.md`](docs/spec/01-vault-format.md).

## Self-hosting (early, not part of the first release)

The sync server works with the CLI only until app sync ships. [`deploy/README.md`](deploy/README.md) runs `allmend-server` with Docker Compose, next to SeaweedFS
as the S3-compatible store, and covers TLS, configuration, backups and checks.

## Contributing

Contributions are welcome. Each one needs a contributor licence agreement (CLA), so the project can
keep offering the code under other licences as well; the agreement will be linked from
[`CONTRIBUTING.md`](CONTRIBUTING.md) before contributions are accepted. CONTRIBUTING.md also covers
setting up, the gate (`make check`) and how changes are reviewed. `CLAUDE.md` holds the binding
rules for people and agents alike.

## Licence

Allmend is free software: the desktop and web client, the CLI, `vault-core` and the other crates in
this repository, and the sync server `allmend-server` are licensed under the GNU Affero General
Public License, version 3 or (at your option) any later version (AGPL-3.0-or-later). See
[`LICENSE`](LICENSE) for the licence text and [`NOTICE`](NOTICE) for the copyright; each source file
carries an SPDX line. The name and logo are not covered by the licence: see
[`TRADEMARKS.md`](TRADEMARKS.md). The app says so in Settings → About Allmend, with a link to this
repository; each desktop package carries `THIRD-PARTY-NOTICES.txt` with the licences of the
third-party software it includes, opened from there.
