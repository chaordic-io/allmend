---
title: Agents in the app — connect an agent (sandboxed by default), agents as colleagues, and what they did
status: building             # proposal | accepted | building | built | dropped
date: 2026-11-29
area: [ux, mcp]
decisions: [2026-11-29-agents-in-the-app-ship-in-the-first-release-local-agents-fir.md, 2026-11-29-capture-requests-reach-a-running-app-over-loopback-with-a-to.md, 2026-11-29-the-desktop-bundles-carry-the-cli-from-a-bundle-only-tauri-c.md]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. Statements about third-party behaviour cite a source; those marked **(verify)** must be
> checked against the primary source before the step that implements them. The spec and
> `docs/decisions/` are updated in the build steps, not here.
>
> Names: written for **Allmend** (docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md):
> the CLI `allmend`, the vault folder `.allmend/`, the guide resource `allmend://guide`, as built.

## Request (verbatim, in order)

"Thinking more aloud. For someone like me, connecting up Allmend with a Claude Code agent is pretty
straightforward: launch it, point it at folder, prompt it to work. But how could you make the
connecting of an agent and Allmend more obvious for non-techies?" (product owner, 2026-11-29)

Then, after four options were offered (1: a "Connect an agent" screen that detects agent apps and
writes their MCP config with one button, a Claude Desktop one-click extension and a "Copy setup"
fallback; 2: agents first-class in the UI: an Agents list, "Give this to an agent" with a ready
prompt, starter tasks; 3: connect by URL through remote MCP and OAuth, which needs the server; 4: a
built-in agent): "I think 1-2 come before a sync server? I like it. Also, it'd be great to actually
surface who the agents are and what they've done visually." (product owner, 2026-11-29)

Then: "I'd even go so far as saying it goes into the first release. It gets a bit more wow-factor
if it does. We should of course allow CLI copilot and Claude also connect easily similarly, as this
is what most people I know will use." (product owner, 2026-11-29)

Then: "And I presume this would still work for a sandboxed Claude, that has access to the vault and
binaries, but nothing else?" (product owner, 2026-11-29)

Then: "I always run agents sandboxed, because I don't want accidental actions outside the scope of
what I am working on." (product owner, 2026-11-29)

## Summary

- **Decided: it ships in the first release** (product owner, 2026-11-29, above): after the rename
  to Allmend and test build 3b, before the publishing pass (.agents/work/main.md "Order" 2–3). It
  goes ahead of LikeC4, version history, procedures and insights. Step 0 records the decision.
- **Scope:** options 1 and 2 (local, no server) plus showing who the agents are and what they did.
  Connect by URL (remote MCP + OAuth) goes into docs/proposals/app-sync.md; a built-in agent is
  vision only (§4).
- **(A) Connect an agent**, in Settings → Agents. It covers the terminal agents most people use,
  **Claude Code** and **GitHub Copilot CLI**, as first-class targets, plus **Claude Desktop** and
  **Cursor**. Each one offers **Run sandboxed** *(recommended)*: a ready container setup that
  mounts only the vault, runs `allmend mcp --vault /vault --as agent:<name>`, and allows network
  only to the agent's model provider. Each one also offers **Connect directly**: one button writes
  the app's MCP entry (diff shown first, Undo, never a secret) or shows the one command to run and
  the folder to start in. "Copy setup" covers every other agent. A live check confirms that the
  agent's first call arrived.
- **The desktop app ships the `allmend` CLI**, which it doesn't today (app/src-tauri/tauri.conf.json:38
  has no `externalBin`). Without it, a non-technical user has nothing to point an agent at. Step 1.
- **(B) Agents as colleagues:** an **Agents** page in the sidebar. Each agent has a recognisable
  identity (its name, an agent mark and a colour, kept in `config.toml`'s existing
  `[agents.<name>]` table), its claim mode, what it is working on (claims), what it is waiting on
  you for (decision tasks), stale claims and recent activity. "Give this to an agent" assigns a
  task and hands over a ready prompt. Starter tasks are offered, never written unasked.
- **(C) What the agents did, visually:** a per-agent timeline of tasks created, claimed, completed
  and asked, and notes edited. A day and week sentence: "Today Claude completed 4 tasks, edited 6
  notes and asked you 1 question". A 7-day bar strip, the Changes feed filterable by agent, and
  "edited by" on notes. This needs one new core piece, a **task-aware description of each
  change**, which is also the Changes feed's long-missing "diff that understands tasks" (06). The
  rest comes from data that exists.
- **Insights** (docs/proposals/insights.md §3.5) later reuses this proposal's activity API and bar
  component. It adds incremental daily buckets and cross-actor comparisons, and duplicates nothing.
- **Everything is local:** nothing leaves the device, and the files stay the source of truth
  (the colour and name sit in `config.toml`; activity is derived from history and can be rebuilt).
- **Effort:** about 33 h of agent time over 10 steps (§6), including verification. The release
  scope is all of it. The polish deferred to after the release is listed in §6.

## Assumptions

None are written into the spec. Everything this proposal doesn't settle is a question in §Q. The
build steps carry each answer, or the recommended answer marked
`(assumed <date>, not confirmed)` where a step can't wait.

## Purpose fit

Section 0: "Agents are first-class collaborators … you bring your own … with the same
accountability (every change has an author, shown in the Changes feed and undoable)". Today that
promise is true only for people who can write an MCP config by hand. This proposal makes bringing
your own agent a button, and makes the accountability visible. Section 0's positioning (where
people and agents coordinate: "who is doing what, what is waiting on whom, and which decisions need
a person") becomes one page. Success measure "an agent session … leaves the vault lint-clean" is
served by sending every connected agent through MCP and the guide.

Sandboxing as the recommended path fits the approvals vision in section 0 ("an agent asks, a person
approves, and the action is carried out with credentials the agent never holds"). A sandboxed agent
reaches the vault and its model and nothing else. Later, the gateway becomes its only door to the
outside (§3.4.6).

No non-goal is touched. A built-in agent (option 4) would make Allmend run a model, which section
0 doesn't promise; it stays vision (§4).

## 1. Current state

What exists and is reused:

- **Actors on every write.** History records `actor` on every change (R-3.3.8, R-3.3.9;
  crates/vault-core/src/history/mod.rs). Agents are `agent:<name>`. A claim's record carries a claim
  note with `by` and `instance`.
  - MCP writes are attributed to `agent:<clientInfo.name>` (R-3.3.41,
    crates/vault-mcp/src/server.rs:46, :255).
  - Direct file edits are attributed to the watcher's actor: the app's own watcher records them as
    `external`, and `allmend watch --as agent:<name>` attributes them to an agent (R-3.3.13;
    crates/vault-cli/src/remote.rs:727, which also runs without a remote).
  - **There is no `--as` on `allmend mcp` today** (crates/vault-cli/src/cli.rs:142-149 has
    `--read-only` and `--instance` only), so an MCP agent's name is whatever its client reports.
    Step 1 adds `--as agent:<name>`.
- **The Changes feed** (R-3.6.23, R-3.10.7): grouped by actor and filtered by actor *kind* (people,
  agents, devices, other apps; app/src/shell/changes/ChangesView.tsx:17). It flags overwrites with
  Restore (R-3.6.72). Each change is worded only per file ("note edited"):
  app/src/shell/changes/describe.tsx:45-48, and app/src/core/types.ts says "TODO(core-api): a
  task-aware description". The core can already filter by one actor (`ChangeFilter.actor`,
  crates/vault-core/src/history/mod.rs:371-388), but the bridge's `HistoryFilter`
  (app/src/core/types.ts) offers only `actorKind`.
- **Assignees and identities** (R-3.6.68): "Assigned to" lists agents as "<name> (agent)". An
  agent on a row gets an agent mark, not initials (R-3.6.13). `listAssignees` comes from R-3.2.33.
- **Claims** (R-3.3.79, R-3.6.70, R-3.10.30): `hold { by, instance, since, stale }` on every row,
  the "Taken by" and "Stale" chips, "Take this" and "Release claim". Claim modes live in
  `config.toml` `[agents.<name>] claim = "assigned" | "unassigned"`, and other keys in those
  tables are kept (R-3.3.4).
- **Blockers and the decision handoff** (R-3.6.69, R-3.6.71, R-3.3.80): `@blocked-by`, the
  derived `is:blocked`, and the "What was decided?" Outcome that the agent reads back through
  `get_task`.
- **The agent guide:** `AGENTS.md`'s managed block, written by `init` and refreshed on open
  (R-3.3.71, R-3.3.72). `allmend help agents` prints it (R-3.3.73). The MCP `instructions` and the
  `allmend://guide` resource carry it to agents that never read the folder, such as Claude Desktop
  (R-3.3.74). The guide is at version 11.
- **The MCP server:** `allmend mcp`, stdio, one vault. `--read-only` limits it to the read tools
  (R-3.3.40, R-3.3.42, R-3.3.48). It offers the prompts `daily-review`, `weekly-review` and
  `triage-inbox` (R-3.3.47).
- **Local CLI and MCP need only the vault folder.** The index, history, claims and the write lock
  are all under `.allmend/`. The only per-user path is the server login's credentials file
  (crates/vault-cli/src/remote.rs:94-99, `$XDG_CONFIG_HOME`), which local use never touches. The
  write lock is an OS file lock on `.allmend/local/write.lock`
  (crates/vault-core/src/vault/fs/native.rs:593-608, `File::lock`). This matters for sandboxes
  (§3.4).
- **Settings** (app/src/shell/views/SettingsView.tsx; 06 "Settings"): vaults, language, date
  format, theme, sync server. It has no Agents section. app-sync.md §Q11 plans "Settings → Agents"
  for *server* agent tokens. This proposal creates the section locally, and app sync adds a
  "Server tokens" part to it.
- **Packaging:** deb, rpm, AppImage, msi and dmg from .github/workflows/release.yml. The desktop
  bundle carries the app only. Users don't get the CLI.

What is missing: any way to connect an agent without hand-writing config, the CLI in the user's
hands, a named identity for MCP agents, a per-agent view, task-level descriptions of changes, and a
sandbox recipe.

Related proposals:

- **agent-collaboration.md:** steps 1–5 are built. Step 6 (review mode, triggers, `next --wait`)
  stays with app sync. The Agents page gets an "Unreviewed" count when review mode lands.
- **insights.md** (accepted, queued after procedures): §3.5 "People and agents" overlaps (C).
  This proposal comes first and builds the shared pieces (the per-change activity description and
  the per-agent summary API, plus our own SVG bars, as insights §Q5 (a) chose). Insights then adds
  incremental daily buckets for long ranges, comparisons across actors, "changes undone by someone
  else", and `stats` blocks, on the same API.
- **approvals.md:** later. An agent token with an approval policy gets its pending changes listed on
  its Agents card. The sandbox (§3.4) is where the approvals story starts.
- **app-sync.md:** gets "connect by URL" (remote MCP + OAuth from the Agents page, the
  `/.well-known/oauth-authorization-server` flow the server already has, SPEC 3.11). Its §Q11
  token list moves into this page's section. The note is added to app-sync.md in step 0.

## 2. Requirements and sources

Third-party behaviour. Step 0 (2026-11-29) checked each against its own current documentation;
for sandboxes only whether the agent runs in a sandbox the user brings (a container,
devcontainer, bubblewrap or a VM) with the vault mounted, the static `allmend` and its MCP line
(decision 2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox-no-generated-sa: no generated
sandbox and no proxy, so their details are not researched);
what that documentation doesn't say stays **(verify)**, to be settled by the step that relies on
it (step 2's real-CLI tests in a temp `HOME` settle the paths a command writes). A target whose
connect mechanism isn't confirmed is "Copy setup" until it is.

- **Claude Code** (verified): `claude mcp add [-s|--scope local|project|user] [--env K=V]
  <name> -- <command> [args…]` (default scope `local`), `claude mcp add-json <name> '<json>'`,
  `claude mcp list`, `get`, `remove`. Local and user scope live in `~/.claude.json` (local under
  `projects["<abs path>"].mcpServers`); project scope is `.mcp.json` (`mcpServers`), which
  interactive sessions ask to approve (`claude -p` and SDK sessions don't). `CLAUDE_CONFIG_DIR`
  moves the whole config, `.claude.json` included. Detected by `claude` on `PATH` or
  `~/.claude.json`. Whether a running session picks up `mcp add` without a restart: **(verify)**.
  Source: https://code.claude.com/docs/en/mcp. It reads `AGENTS.md` when no `CLAUDE.md` is
  present (R-3.3.75, as pinned).
- **Claude Code in the user's sandbox** (verified): documented to run in a devcontainer (the Dev
  Container Feature `ghcr.io/anthropics/devcontainer-features/claude-code:1.0`, or npm
  `@anthropic-ai/claude-code`), with MCP servers at project scope (`.mcp.json` in the container's
  working folder) and their binaries installed in the container: the static `allmend` and the
  vault mounted fit that as they are. Source: https://code.claude.com/docs/en/devcontainer.
  Claude Code's own Bash sandbox (https://code.claude.com/docs/en/sandbox-environments.md):
  what it confines **(verify; §4)**.
- **GitHub Copilot CLI** (verified): `copilot mcp add [--env K=V] <name> -- <command> [args…]`,
  `copilot mcp remove <name>`, `copilot mcp list [--json]`, and `/mcp add` in a session (no
  restart). User config `~/.copilot/mcp-config.json` (`mcpServers`, entries with `type: "local"`,
  `command`, `args`, `env`, `tools`), moved by `COPILOT_HOME`. Project files `.mcp.json` (wins)
  and `.github/mcp.json`, from the working directory up to the repository root, only in a trusted
  folder; `.vscode/mcp.json` is not read. `XDG_CONFIG_HOME`: **(verify)**. Detected by `copilot`
  on `PATH` or `~/.copilot/`. In the user's sandbox: installed by npm (`@github/copilot`, Node 22+)
  in any Linux container, signed in headless by a token variable (`COPILOT_GITHUB_TOKEN`); no
  container page of its own **(verify)**. Sources:
  https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers,
  https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference.
- **OpenAI Codex CLI** (new, verified): `codex mcp add <name> [--env K=V…] -- <command>
  [args…]`, `codex mcp list`. Config is TOML, `~/.codex/config.toml`, one
  `[mcp_servers.<name>]` table (`command`, `args`, `env`, `env_vars`, `cwd`, `enabled`), and
  `.codex/config.toml` per project, read only in a trusted project. `CODEX_HOME` moves the folder
  (which must exist). A `codex mcp remove` is not on the page **(verify; else Disconnect edits
  the TOML table)**; the Windows path beyond `~` **(verify)**. Detected by `codex` on `PATH` or
  `~/.codex/`. In the user's sandbox: an npm (`@openai/codex`) or single-binary install
  in a container; no container page found **(verify)**. Source:
  https://learn.chatgpt.com/docs/extend/mcp?surface=cli (the old developers.openai.com/codex/mcp
  redirects there).
- **Gemini CLI** (new, verified): `gemini mcp add [-s|--scope user|project] [-e K=V]
  <name> <command> [args…]` and `gemini mcp remove [-s …] <name>`; the default scope is
  **project** (`.gemini/settings.json` in the working folder), so Connect passes `-s user`
  (`~/.gemini/settings.json`, `mcpServers`). `GEMINI_CLI_HOME` moves the folder holding
  `.gemini`. Detected by `gemini` on `PATH` or `~/.gemini/`. In the user's sandbox: an npm install (`@google/gemini-cli`
  **(verify)**) signed in by `GEMINI_API_KEY`; Gemini CLI also documents running itself in Docker
  or Podman (`GEMINI_SANDBOX=docker|podman`), where an MCP server must be inside that container
  **(verify how its sandbox reaches a host MCP binary)**. Its documentation says Gemini CLI
  "was replaced by Antigravity CLI on June 18th, 2026" for unpaid-tier and Google One users:
  the target stays for the others, its future **(verify before the release)**. Sources:
  https://geminicli.com/docs/tools/mcp-server/, https://geminicli.com/docs/reference/configuration/,
  https://geminicli.com/docs/get-started/authentication/.
- **Claude Desktop** (verified): `claude_desktop_config.json` with `mcpServers`, at
  `~/Library/Application Support/Claude/` (macOS), `%APPDATA%\Claude\` (Windows), and now also
  `~/.config/Claude/` on **Linux**, listed as supported. It reads the config at start: a full quit
  and reopen. The Microsoft Store (MSIX) install's virtualised path
  (`%LOCALAPPDATA%\Packages\Claude_<id>\LocalCache\Roaming\Claude\`) is from bug reports only
  **(verify)**. Source: https://modelcontextprotocol.io/docs/develop/connect-local-servers. Its
  one-click format is the **MCP Bundle** (`.mcpb`): `manifest.json` with `server.type` one of
  `node`, `python`, `binary`, `uv`, a relative `command` (`.exe` added on Windows),
  `compatibility.platforms` `darwin`/`win32`/`linux`; `manifest_version` "0.3" in the spec text
  but "0.4" in an example **(verify, after the release: §Q8)**. Source:
  https://raw.githubusercontent.com/modelcontextprotocol/mcpb/main/MANIFEST.md.
- **Cursor** (verified): `~/.cursor/mcp.json` (user) and `.cursor/mcp.json` (project),
  `mcpServers` (`type: "stdio"`, `command`, `args`, `env`, `envFile`); a server change needs a
  restart of Cursor. Install link `cursor://anysphere.cursor-deeplink/mcp/install?name=<name>&config=<base64
  of the server object's JSON>`. Sources: https://cursor.com/docs/context/mcp,
  https://cursor.com/docs/context/mcp/install-links.
- **VS Code** (verified, with a change): `code --add-mcp '{"name":…,"type":"stdio","command":…,"args":[…]}'`
  adds a server to the user profile's `mcp.json`. That file and `.vscode/mcp.json` use the key
  `servers`; the documentation now calls `.vscode/mcp.json` part of a deprecated "Local harness"
  and prefers the format shared with Copilot CLI: `mcpServers` in a workspace `.mcp.json` (behind
  the experimental `chat.mcp.workspaceRootConfig.enabled`) or `$COPILOT_HOME/mcp-config.json`
  (default `~/.copilot/mcp-config.json`), **the same file as Copilot CLI's**. So one Copilot CLI
  connection also reaches VS Code's agent mode. The profile `mcp.json`'s path per OS isn't given,
  and there is no `--remove-mcp` **(verify; Disconnect needs the path)**. Detected by `code` on
  `PATH`. Sources: https://code.visualstudio.com/docs/copilot/customization/mcp-servers,
  https://code.visualstudio.com/docs/agents/reference/mcp-configuration.
- **OpenClaw** (new, verified): an MCP client with its own commands, `openclaw mcp set <name>
  '<json>'` (`{"command":…,"args":[…]}`), `openclaw mcp add <name> --command <cmd> --arg <a>…`,
  `openclaw mcp unset <name>`, `list`, `show`, `status`. Servers are kept under `mcp.servers` in
  `~/.openclaw/openclaw.json` (JSON5 with a strict schema: an unknown key stops its Gateway, so
  we use its command, never the file). `OPENCLAW_CONFIG_PATH` moves the file. The Gateway reloads
  the config itself. Detected by `openclaw` on `PATH` or `~/.openclaw/`. Windows paths
  **(verify)**. A Docker install is mentioned on its install page, details **(verify)**. Sources: https://docs.openclaw.ai/cli/mcp.md,
  https://docs.openclaw.ai/gateway/configuration.
- **Hermes Agent** (Nous Research; new, verified): no generic add command (`hermes mcp add`
  takes presets only), so Connect edits YAML: `mcp_servers.<name>: {command, args, env}` in
  `config.yaml` under `HERMES_HOME` (default `~/.hermes/`; Windows `%LOCALAPPDATA%\hermes\`).
  `/reload mcp` in a session, or `hermes gateway run` picks edits up within about a minute.
  Detected by `hermes` on `PATH` (`~/.local/bin/`, Windows `%LOCALAPPDATA%\hermes\bin\`) or the
  folder. A Docker layout is documented (code in `/opt/hermes`, data mounted at `/opt/data`), so
  it runs in a container the user brings (Source:
  https://hermes-agent.nousresearch.com/docs/getting-started/installation). Source:
  https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp.
- **Goose** (now under the Agentic AI Foundation, `github.com/aaif-goose/goose`; new, verified):
  YAML `extensions.<id>: {type: stdio, name, enabled: true, cmd, args, env_keys: [], envs: {},
  timeout: 300}` in `~/.config/goose/config.yaml` (macOS, Linux) or
  `%APPDATA%\Block\goose\config\config.yaml` (Windows); `goose configure` is interactive only, and
  a file edit needs a restart of Goose. Its `goose://extension?cmd=…` install link seems to allow
  only `jbang`, `npx`, `uvx`, `goosed` and `docker` as `cmd` **(verify; so not used)**. Detected by
  `goose` on `PATH` or the config folder. Running it in a container: **(verify)**.
  Source: https://goose-docs.ai/docs/guides/config-files (the old block.github.io pages are gone).
- **GUI apps on macOS don't inherit the shell's `PATH`**, so configs written for GUI apps use an
  absolute path to `allmend` *(convention; every config Connect writes does, so it holds either
  way)*.
- **The AppImage** (verified): `$APPIMAGE` is the `.AppImage` file's absolute path, `$APPDIR` the
  mount point. That the mount (`/tmp/.mount_*`) moves per launch isn't in the documentation
  **(verify)**, so nothing points into it either way. Source:
  https://docs.appimage.org/packaging-guide/environment-variables.html.
- **Tauri sidecars** (verified): `bundle.externalBin: ["binaries/allmend"]`, resolved from
  `src-tauri`, takes `binaries/allmend-<target triple>[.exe]` and ships it beside the app's
  program without the triple (the shell plugin resolves a sidecar as `current_exe()`'s folder,
  from its source code). Tauri's build script checks and copies the file, so it must exist before
  the app crate builds (decision 2026-11-29-the-desktop-bundles-carry-the-cli-from-a-bundle-only-tauri-c).
  Our deb build puts it at `/usr/bin/allmend` beside `/usr/bin/allmend-app` (seen in the
  AppImage's and deb's layout); where msi and dmg put it **(verify in the release build)**.
  Source: https://v2.tauri.app/develop/sidecar/.
- **Mounts in the user's sandbox:** two points are verified by a spike in step 7: whether **file locks (`flock`) and inotify events cross a bind mount** between
  host and container. They do on a Linux host (one kernel). Under Docker Desktop on macOS and
  Windows (a VM, virtiofs or gRPC-FUSE) they are **(verify)**.
- **Accessibility:** WCAG 2.2 AA: 1.4.1 (colour isn't the only means), 1.1.1 (text alternatives
  for charts), 4.1.3 (status messages). Source: https://www.w3.org/TR/WCAG22/.

## 3. Design

### 3.1 Shipping the CLI with the app (prerequisite)

- The desktop bundle carries `allmend` as a Tauri sidecar (`externalBin`, one per target triple).
  On each start the app copies it to a **stable per-user path** if its version differs:
  `~/.local/share/allmend/bin/allmend` (Linux), `~/Library/Application Support/app.allmend/bin/allmend`
  (macOS), and `%LOCALAPPDATA%\Allmend\bin\allmend.exe` (Windows) *(convention)*. Every config
  points to that path, which survives AppImage remounts and app updates.
- "Use `allmend` in my terminal" is a separate button that adds that folder to `PATH` (the shell
  profile on Linux and macOS, the user `Path` on Windows), shown as a diff with Undo (§Q9).
- Linux static (musl) builds for x86_64 and aarch64 are published with each release, with SHA-256
  sums, for containers (§3.4) *(convention)*.
- Flatpak (planned in 06, not built) can't write host config files or start host binaries. If it
  ships, its Agents section offers "Copy setup" only *(convention)*.
- **`allmend mcp --as agent:<name>`** (new; R-3.3.41 is extended): the name a write is attributed
  to, overriding `clientInfo.name`, validated as R-3.3.8 says. Every config Connect writes passes
  it, so the Agents page names agents the way the user named them.
- **Presence:** `allmend mcp` notes "seen" in `.allmend/local/agents/<name>.json` (`{last_seen,
  client, read_only, instance}`), on `initialize` and at most once a minute after. The file is
  device-local, never synced and never in history *(convention: ephemeral device state like the
  sync status, not vault content, so the source-of-truth rule holds; §Q12)*. It powers
  "Connected · last used 2 min ago" and the connection test.

### 3.2 (A) Connect an agent: Settings → Agents

A section in Settings and a "Connect an agent" button on the Agents page lead to the same panel.
It lists **targets**. Targets are **data**, not branches (E4): each entry has a name, its detection
probes per OS, its config location per OS and scope, its format (`mcpServers` JSON, `servers`
JSON, or "run this command"), its own add/remove command if it has one, whether it can run
sandboxed, and its network allowlist (§3.4). A unit test reads the table. A new agent app is one
entry.

**Targets in the release:**

| Target | Detected by | Connect directly | In the user's own sandbox (vault mounted, static `allmend`, MCP line) |
|---|---|---|---|
| Claude Code | `claude` on `PATH` (`which`/`where`), `~/.claude.json` | runs `claude mcp add --scope local allmend-<vault> -- <allmend> mcp --vault <path> --as agent:<name>` in the vault folder; shows the command and "start Claude Code in: <vault folder>" | yes *(recommended)*: documented devcontainer, project-scope `.mcp.json` |
| GitHub Copilot CLI | `copilot` on `PATH`, `~/.copilot/` | runs `copilot mcp add allmend-<vault> -- <allmend> mcp --vault <path> --as agent:<name>` (user level, named per vault); shows the command and the folder. VS Code's agent mode reads the same file | yes *(recommended)*: npm install in a container, token sign-in; no container page **(verify)** |
| OpenAI Codex CLI | `codex` on `PATH`, `~/.codex/` | runs `codex mcp add allmend-<vault> -- <allmend> mcp --vault <path> --as agent:<name>` (user level); Disconnect removes the `[mcp_servers.allmend-<vault>]` table **(verify: no `remove` documented)** | yes *(recommended)*: npm or binary install in a container **(verify: no container page)** |
| Gemini CLI | `gemini` on `PATH`, `~/.gemini/` | runs `gemini mcp add -s user allmend-<vault> <allmend> mcp --vault <path> --as agent:<name>` (`-s user`: its default is the project); `gemini mcp remove -s user` | yes *(recommended)*: npm install with `GEMINI_API_KEY`; its own Docker sandbox **(verify)** |
| Claude Desktop | macOS `/Applications/Claude.app` or the config folder; Windows the `%APPDATA%\Claude` folder or the install; Linux `~/.config/Claude/` | merges one `mcpServers` entry into `claude_desktop_config.json`; "Quit and reopen Claude Desktop". The MSIX path **(verify)** | no (a GUI app on the host); read-only offered |
| Cursor | `~/.cursor/`, the app install | merges into `~/.cursor/mcp.json` (or offers the deep link); "Restart Cursor" | no (GUI); read-only offered |
| VS Code | `code` on `PATH` | runs `code --add-mcp '<json>'` (user profile) | no (GUI); read-only offered. **Copy setup until** the profile `mcp.json` path per OS is confirmed (Disconnect needs it; step 2) |
| OpenClaw | `openclaw` on `PATH`, `~/.openclaw/` | runs `openclaw mcp set allmend-<vault> '<json>'`; `openclaw mcp unset` to disconnect | Docker install mentioned **(verify)**; "Copy setup" for it until then |
| Hermes Agent | `hermes` on `PATH`, `~/.hermes/` (`HERMES_HOME`) | merges one `mcp_servers` entry into `config.yaml` (YAML: the minimal edit needs a YAML-aware editor, step 2); "`/reload mcp`" | yes: a documented Docker layout (the line in its `config.yaml` names `/vault`) |
| Goose | `goose` on `PATH`, its config folder | merges one `extensions` entry (`type: stdio`) into `config.yaml` (YAML, step 2); "Restart Goose" | **(verify)**; "Copy setup" for it until then |
| Anything else | — | **Copy setup**: the JSON entry and the command line | **Use in your sandbox**: the binary, the mount, the MCP line |

Detection only checks whether the files or commands exist. The app reads no other app's content
except the one config file it is asked to change *(convention)*.

**The flow, per target:**

1. **Choose how:** "Run sandboxed (recommended)" or "Connect directly", where both exist. The
   sandboxed choice says why in one line: "Shows the steps to run the agent in your own sandbox
   with only this vault mounted." (reworded 2026-11-29 from "The agent can see this vault and
   nothing else", which the app can't enforce in a sandbox the user brings; review app-ui-tasks#4)
2. **Name and access:** the agent's name (default `claude`, `claude-desktop`, `copilot`,
   `codex`, `gemini`, `cursor`, `vscode`, `openclaw`, `hermes` or `goose`, editable; §Q5), shown with its generated mark and colour (§3.3). Then "Can edit" or
   "Can only read" (`--read-only`; §Q6).
3. **Review the change:** for a file write, a diff of the other app's config file (only our entry
   added), the file's path, and "Nothing secret is written: the setup names a program and a folder
   on this computer." For a command, the exact command. For a sandbox, the files and where they go.
4. **Connect:** the write is a minimal JSON (or, for Hermes Agent and Goose, YAML) edit that
   inserts or replaces our one key and keeps the rest of the file byte for byte *(convention;
   spike in step 2 on the edit libraries)*. A backup `<file>.allmend-backup` is written first.
   Where the app has its own command (Claude Code, Copilot CLI, Codex CLI, Gemini CLI, VS Code,
   OpenClaw), we run that command instead of editing its file *(convention: their file
   may hold much else, such as Claude Code's `~/.claude.json`)*.
5. **Test:** "Waiting for <name>…" with one suggestion to type into the agent ("What's in my
   Allmend inbox?"), localised. The first `initialize` or tool call (presence, §3.1) turns it into
   "Connected", and the first write appears live on the Agents page. If nothing arrives in a while,
   the app shows a hint per target (restart Claude Desktop; trust the folder in Copilot CLI;
   approve the server in Claude Code).
6. **Manage:** each connection is listed (target, scope, file or command, name, access, last seen)
   with **Disconnect**. Disconnect removes only our key, and only while it is still the one we
   wrote. A key changed by hand is shown and left alone. **Undo** right after connecting restores
   the backup when the file is unchanged since. The record of what we wrote lives in
   `<app config>/connections.json` on the device, never in the vault *(convention)*.

**Project-level vs user-level config for terminal agents.** The question is whether Connect writes
`.mcp.json` into the vault folder.

- **User level / Claude Code's local scope** *(recommended)* stays outside the vault. It names an
  absolute path that is right on this machine only. It never syncs, never lands in git, and needs no
  approval prompt. Claude Code's local scope still binds it to the vault folder.
- **`.mcp.json` in the vault** is picked up by Claude Code and Copilot CLI wherever the vault is
  opened. But the vault is synced and shared and may be in git, so this machine's absolute path
  reaches other devices and members and breaks there. Every member's agent would share one name.
  Claude Code asks for approval of project servers, which is friction for the target user. The
  file is also hidden, so the app's watcher ignores it (R-3.3.13). Its only real use is the sandbox
  (§3.4), where the paths are the container's and the same everywhere.
- §Q2 asks. Either way, no secret is ever written to a config file: stdio MCP needs none.

**The web build** shows the Agents page (B, C) but not Connect: no local process can reach an OPFS
vault. It says "Connect agents from the desktop app; connecting from here comes with sync"
(app-sync.md). **Phone width:** Connect is desktop-only. The Agents page is one column (§3.5).

### 3.3 (B) Agents as colleagues: the Agents page

A sidebar item **Agents**, under Changes. It shows the number of decisions waiting on you, if any.
It lists every agent known in the mounted vaults: the `agent:*` actors in history, the `agent:*`
assignees (`listAssignees`), the `[agents.*]` tables in `config.toml`, and the device's connections.
They are deduplicated by name, and those with activity come first.

**Identity:**

- An agent's colour and display name live in **`config.toml` `[agents.<name>]`**: `label =
  "Claude"`, `color = "teal"`. The colour is one of a fixed palette of 12 named tokens, chosen to
  pass contrast in light and dark. These are new keys beside `claim`, and today's code already keeps
  unknown keys (R-3.3.4). The colour is visible to every member, which is right in a shared vault
  (§Q4).
- Without a `color`, the colour is generated from the name by a stable hash into the palette
  *(convention)*. The mark is the existing agent mark (R-3.6.68) on that colour, never initials
  (§Q3).
- Task files carry only `agent:<name>`, as today. Nothing else about agents is written into notes.
- Editing the name or colour on the card writes `config.toml` as the actor `app`.

**Each agent's card** (and a detail view on click):

- The header: the mark, the name, "agent", the connection ("via Claude Code · sandboxed · last
  used 2 min ago", from presence), and access.
- **Claim mode:** "Only tasks given to it" or "Also unassigned tasks" (`assigned`/`unassigned`,
  R-3.3.79). The setting writes `config.toml`.
- **Working on now:** tasks it holds (`hold.by` is the agent), with since when. Each is a normal
  task row, with its chips and actions.
- **Waiting on you:** tasks assigned to it that are blocked (`assign:agent:<name> is:blocked`),
  each with the open blocker that is not assigned to an agent (the decision task, R-3.6.71), and an
  "Answer" action that opens that task. This is the "asked you a question" count.
- **Stale:** held tasks with `hold.stale`, with "Release claim".
- **Assigned, not started:** `assign:agent:<name> is:open` not held, for example "3 waiting for it".
- **Today / this week** (§3.4) and the latest 10 events, then "See all in Changes", which opens the
  Changes feed filtered to this actor.
- **Unreviewed** (with review mode, later) and **Pending approvals** (with approvals, later) are
  slots left for those features. Neither is in the release.

All of these come from queries and rows that exist today, plus the activity API. No new indexing
is needed for B.

**"Give this to an agent"**, in a task's "…" menu and its detail panel:

- It picks an agent (the known ones, or "Connect an agent…"). It assigns `@assign(agent:<name>)`
  as one op (and gives the task an `@id`), then shows a **ready prompt** to copy, in the UI
  language: "In my Allmend vault, work on the task t-…: "<title>". Claim it first, follow
  AGENTS.md, and if you need a decision from me, create a task for me and mark yours blocked by
  it." Every instruction in it names a tool that exists, and a test pins the prompt to the tool
  list (CLAUDE.md "Claims match the code").
- For a terminal agent the card also shows `cd "<vault>" && claude "<prompt>"` (or the `copilot`
  equivalent; flags **(verify)**). For a sandboxed agent it shows the command that starts the
  container with the prompt.
- A new MCP prompt `work-on-task {id}` (beside R-3.3.47's) gives the same text, so Claude Desktop
  users pick it from the prompt menu.

**Starter tasks:** the empty Agents page offers "Try it: add three starter tasks". The button adds,
for example, "Summarise my inbox into a note", "Find tasks without a due date and suggest one" and
"Ask me one question about what matters this week", assigned to the chosen agent, in a project
"Getting started with agents". Nothing is written without the click (§Q7).

### 3.4 Sandboxed agents (the recommended path)

**What works in a sandbox:** everything local. The CLI and `allmend mcp` need the vault folder and
nothing else (§1): no `HOME`, no user config, no network. Claims are a compare-and-swap under the
vault's file lock, history attribution is in `.allmend/local/history/`, and the Agents page reads
the same files. A sandboxed agent's work is therefore as visible and as undoable as any other.

**What the app's Connect button can't do:** reach inside a container. It **generates** the setup
instead.

**3.4.1 The generated setup.** "Run sandboxed" writes a folder outside the vault, by default
`<app data>/sandboxes/<vault>-<agent>/` *(convention; the vault is synced and shared, so the setup
stays out of it)*, and shows "Open folder", "Copy command" and the files. It contains:

- `Dockerfile`: a pinned base image, the agent CLI (Claude Code from its Dev Container Feature or
  pinned npm, or Copilot CLI pinned; both **(verify)**), and the pinned `allmend` musl binary from
  the release with its SHA-256 checked. On a Linux host, the stable per-user copy (§3.1) can be
  mounted read-only instead. The container runs as a non-root user.
- `compose.yaml`: the agent service on an `internal: true` network, plus a small egress proxy on
  the internal and default networks (§3.4.2). It has one bind mount, **`<vault>` → `/vault`
  read-write**, and nothing else from the host: no home folder, no SSH keys, no Docker socket. The
  root filesystem is read-only, with a writable tmpfs for `/tmp` and a named volume for the agent's
  own state (`CLAUDE_CONFIG_DIR` and the Copilot equivalent, **(verify)**), so the user signs in once.
- `.mcp.json` *in the container's working folder, not in the vault*: `{"mcpServers": {"allmend":
  {"command": "allmend", "args": ["mcp", "--vault", "/vault", "--as", "agent:<name>"]}}}`, with
  `--read-only` when chosen. The container's paths are the same on every machine.
- `devcontainer.json` pointing to the same Dockerfile and compose service, for people who open it
  in VS Code or Cursor.
- `README.md`: the one command (`docker compose run --rm agent`, or `podman compose`), how to sign
  in, and the trade-offs, all in the UI language.

**Secrets are never written into the files.** The agent's own credential is either a sign-in
inside the container (kept on its volume) or an environment variable the user sets
(`CLAUDE_CODE_OAUTH_TOKEN` / `ANTHROPIC_API_KEY`; the Copilot token variable **(verify)**). The
files name the variable and never hold its value.

The same output is "Copy sandbox setup" for any other agent: the MCP line, the mount, the
environment, and the binary on `PATH`.

**3.4.2 Network.** "Network off" can't be absolute: the agent needs its model provider. Allmend's
MCP needs no network at all. The options:

- **(a) An egress proxy with a domain allowlist** *(recommended)*. The agent's network is internal.
  Its only route out is a proxy that allows `CONNECT` to the target's listed domains: Anthropic's
  inference and auth domains for Claude Code, from network-config.md, and GitHub Copilot's API and
  auth domains for Copilot CLI. The proxy is set through `HTTPS_PROXY`, and whether each CLI honours
  it is **(verify)**. The allowlist is the targets table's data, shown to the user and editable.
  It survives IP changes because it is by name.
- **(b) An in-container firewall** (iptables by IP, as Anthropic's `init-firewall.sh`): it needs
  `NET_ADMIN`/`NET_RAW`, drifts as IPs change, and is a script to maintain. We offer it as an
  alternative for people who already use the reference container.
- **(c) `--network none`:** only for an agent with a local model. It is offered as a switch.

A sandbox is an outer limit, not a guarantee: the agent can still change anything in the vault
(history and Undo cover that), and it can send vault content to the allowed domains, which is how
a model works. The README says so in plain words.

**3.4.3 Attribution of direct file edits.** Everything through MCP is attributed to
`agent:<name>`. Edits made with the agent's own file tools (Claude Code's Edit tool) land in the
folder and are seen by whichever watcher records them first: the app's (`external`) or an
`allmend watch --as agent:<name>` running in the sandbox. The two race at the same 150 ms debounce
(R-3.3.13).

- *(Recommended)*: the sandbox runs `allmend watch --as agent:<name>` beside the agent. The app's
  watcher **defers** for a short grace period (e.g. 2 s) to a live in-vault watcher that announces
  itself through presence (§3.1), so the agent's edits are named after it.
- The guide already says to change state through MCP or the CLI (version 11), and the ready prompt
  repeats it.
- On a Docker Desktop host, whether the host's watcher sees the container's edits at all is part
  of the step 7 spike.

**3.4.4 Locks across the boundary.** On a Linux host, `flock` on `.allmend/local/write.lock` is
shared by host and container (one kernel). On Docker Desktop (macOS, Windows, Linux) and in VMs it
most likely is not: the step 7 spike (docs/spikes/2026-11-30-sandbox-mounts.md) found FUSE keeps
locks inside the VM and QEMU's 9P server ignores them, and lost one add in 80 in a simulation.
Fix (ii) was built: every writer also takes a lock folder with a lease, which holds across such
mounts (decision 2026-11-30-writers-also-take-a-lock-directory-with-a-lease-so-the-write,
R-3.3.7); fix (i), pausing the app's writes, was turned down there. The sandbox's "Check
connection" verifies it on the person's own setup (R-3.3.93), and the app also checks for changes
on a timer where a mount reports none (R-3.6.87).

**3.4.5 Which agents can run sandboxed.** The four terminal agents (Claude Code, Copilot CLI,
Codex CLI, Gemini CLI) can, in the user's own sandbox (§Q-a, §2), and so can Hermes Agent. GUI
agents (Claude Desktop, Cursor, VS Code) run on the host and get "Connect directly", with
read-only offered. OpenClaw and Goose in a sandbox are (verify) (§2). The **Recommended setup** help page (in-app, under Help, also on allmend.app with the
first release) explains why sandboxed is recommended, what it protects and what it doesn't, the
Docker or Podman install, signing in, and the network allowlist. It claims only what is built.

**3.4.6 How this lines up with approvals.** The sandbox gives an agent two doors: the vault
(through MCP, attributed and undoable) and its model. Approvals (docs/proposals/approvals.md;
decision 2026-11-28-third-party-actions-come-through-an-mcp-and-openapi-gateway) add the third:
actions on other systems go through Allmend's gateway, which holds the credentials and carries
them out only with a person's approval. In the sandbox that becomes one more allowlisted domain
(the gateway), and still no credentials inside. So "sandboxed by default" now is the deployment
shape the approval proxy needs later. The Agents card's "Pending approvals" slot is where it will
show.

### 3.5 (C) What the agents did, visually

**New core piece: the activity of a change.** For each history record, the core compares the
before and after versions of the note with the one parser (vault-core). It matches tasks by `@id`,
then by line identity as the merge does, and emits **events**:

- task created, completed, reopened, cancelled, status changed
- assigned or unassigned
- blocker added or removed
- claimed or released (taken from the record's claim note, R-3.3.9, with no diff needed)
- outcome written
- note created, edited, renamed or deleted
- **asked a person:** a change that adds `@blocked-by` pointing at a task assigned to a
  non-agent, or unassigned, in the same group

Each event carries the task's id and title as of then. The structure is worded per locale in the
app, as the Changes feed does today.

- **Cached, derived, rebuildable:** results are stored in `.allmend/local/activity/` keyed by
  change id *(convention)*. A property test checks that the cache equals a recomputation from
  history after any sequence of edits, and deleting the folder only costs time.
- **Bounded:** computed lazily for what is shown (the newest page, a day, a week). Parsing is
  linear in the note's size, and a cached change is never parsed again.
- **Budgets** (on R-3.2.28's 10,000-note vault and insights' 100,000-note target):
  - a week of one active agent (5,000 changes) summarises in under 200 ms cold and under 20 ms
    warm;
  - the Agents page's first paint is under 100 ms from cache.
  - A benchmark test fails over budget.
- **Compaction** (R-3.3.12) merges records older than 30 days per file and day, so older activity
  is per-day and coarser. The release shows today, this week and the last 30 days, all within the
  retention window. Long ranges are insights' buckets.
- **It also fills the Changes feed's "diff that understands tasks"** (06: "completed *Pick
  hosting*"), which describe.tsx has had as a TODO. One feature closes both.

**What it costs, and what is free:**

| Surface | Data | Cost |
|---|---|---|
| Agents list, Working on, Waiting on you, Stale, Assigned | history actors, `listAssignees`, `config.toml`, queries and `hold` | free (exists) |
| Changes feed filtered by one agent | `ChangeFilter.actor` exists in the core; add `actor` to `HistoryFilter` and the bridges | small |
| "Edited by Claude · 2 min ago" on a note's header | the newest record of the note's lineage (`note_lineage`, history/mod.rs) | small |
| Agent mark on rows it holds or is assigned | `hold`, assignees (R-3.6.13) | free |
| Agent mark on rows it *last changed* | activity events per task | needs the activity piece |
| Per-agent timeline, the day/week sentence, the 7-day bars | activity events | the new piece |

**Surfaces:**

- **Today / this week**, on each card and as a summary band at the top of the Agents page: "Today
  Claude completed 4 tasks, edited 6 notes and asked you 1 question." It uses ICU plurals per
  locale and `Intl.ListFormat` for the list, never English list rhythm (CLAUDE.md "Translations").
  Each count is a link to the matching events.
- **Timeline:** events newest first, grouped by day (as Changes groups), each with its task or note
  as a link and Undo where the Changes feed offers it (the same change).
- **7-day bars** per agent (completed, created, edited): our own small SVG, insights §Q5 (a). It
  has a text summary and a table alternative (WCAG 1.1.1), and the colour is the agent's with a
  pattern for the second series (1.4.1).
- **Changes feed:** the actor-kind filter gains the agents by name, the entry's actor shows the
  agent's mark and colour, and the wording becomes task-aware.
- **Live:** while the Agents page is open, new events slide in. They are announced politely and at
  most once per 30 s per agent (an `aria-live="polite"` summary, WCAG 4.1.3), and motion is off
  with `prefers-reduced-motion`. No toasts in the release (§Q11).

### 3.6 Accessibility, locales, layout, privacy

- **Accessibility:** every mark has an accessible name ("Agent Claude"). Colour is never the only
  cue: the name and the word "agent" are always there. Cards are a list of articles with headings.
  The Connect flow is a dialog with a focus trap and labelled steps. Diffs are readable as text.
  Every action works from the keyboard.
- **12 locales:** all copy goes in the catalogues (`app/src/i18n/locales/`), written for each
  market (CLAUDE.md), with i18n completeness in the gate. Product names (Claude Code, Copilot CLI,
  Claude Desktop, Cursor) and agent names are never translated. Commands and file contents stay as
  they are. The ready prompt is in the UI language, and the agent reads any language. de-CH has no
  ß.
- **Phone width:** the Agents page is one column of cards, the bars scale, and the timeline wraps.
  Connect is hidden on the web and on mobile, with the line from §3.2. A screenshot test covers
  phone, tablet and desktop.
- **Privacy:** everything is local. Detection checks only whether files and commands exist; the
  app reads and writes only the config file the user approved. No telemetry. The vault path in
  another app's config is in a user-level file on this device only. The sandbox setup holds no
  secrets. No personal data goes into logs (E9).

## 4. Options considered

- **Connect by URL (remote MCP + OAuth):** needs the server. It goes into app-sync.md, as the
  product owner placed it ("1-2 come before a sync server").
- **A built-in agent (option 4):** Allmend would run a model, pick providers, handle keys and
  bill. It is vision only. "Bring your own" is the positioning (section 0).
- **A Claude Desktop `.mcpb` extension in the release:** one double-click, a native folder picker,
  and no config file touched. But it carries the binary per platform, has its own manifest to
  maintain, and covers one target, while writing the config covers it today. *Recommended for right
  after the release* (§Q8).
- **Only "Copy setup", never writing other apps' files:** the safest, and still a barrier for the
  target user, which is the whole point of the request. Kept as the fallback (§Q1).
- **Editing other apps' JSON files even where they have a command:** fewer moving parts. But
  Claude Code's `~/.claude.json` holds much else, and their command knows their format. Turned down
  where a command exists.
- **`.mcp.json` in the vault by default:** turned down as the default (§3.2). A per-machine path in
  a shared, synced folder.
- **The desktop executable doubling as the CLI** (`Allmend mcp …`): one binary, but it links the
  webview, starts slower, and a GUI-subsystem binary on Windows has awkward stdio **(verify)**.
  Turned down for a sidecar copy.
- **Claude Code's built-in Bash sandbox instead of a container:** lighter, with no Docker. But it
  confines Claude Code's shell commands, not every tool, and only that agent **(verify)**. Offered
  on the help page as a lighter alternative for Claude Code, not as the recommended setup.
- **An in-container firewall rather than a proxy:** listed in §3.4.2 as (b). It drifts by IP and
  needs capabilities.
- **Storing agent colours on the device only:** every device would show different colours, and
  shared vaults would disagree. Turned down for `config.toml` (§Q4).
- **Computing activity from history on every view without a cache:** fine for today's volumes,
  but it fails insights' large-vault target. The cache is cheap and rebuildable.
- **Guessing that `external` edits came from an agent** (one that was active nearby): never. A
  wrong name is worse than "another app" (section 0: accountability). Attribution comes from an
  actor that says who it is (§3.4.3).
- **Toasts for agent activity:** noisy, and they belong to notifications (after app sync). The
  release has a badge and the page.

Checked against earlier decisions (`discipline decisions search agent`, `mcp`): nothing listed here
was turned down before. The AGENTS.md decision (2026-11-27-agents-md-keeps-a-managed-block-…) and
R-3.3.75 (no `CLAUDE.md`) stand. Nothing here writes into `AGENTS.md` beyond its managed block's
next version.

## 5. Tests and verification

- **Unit and property** (vault-core, the app):
  - the activity of a change: every event kind from golden before/after pairs;
  - property: cached activity equals recomputation after any edit sequence, events never name a
    task absent from both versions, and a claim note always yields its event;
  - the "asked a person" rule;
  - `--as` parsing (R-3.3.8);
  - the targets table: every entry has a path per supported OS, a format and a test;
  - the JSON merge: inserting or replacing our key keeps every other byte (property over generated
    JSON, comments refused with a message where the format has none) and is idempotent;
    Disconnect removes only an unchanged key of ours.
- **The ready prompt and `work-on-task`** name only tools that exist (pinned to the server's tool
  list). The help page and README claims are pinned where they can be.
- **Real services, not mocks (E5):**
  - `allmend mcp --as agent:x` driven by a real MCP client over stdio: the writes are
    attributed, and presence is written;
  - **Claude Code config in a temp `HOME`:** with the real `claude` CLI installed in CI (pinned),
    Connect runs `claude mcp add --scope local` with `HOME` set to a temp folder; `claude mcp list`
    there shows the entry pointing at the stable `allmend` path, and Disconnect removes it;
  - the same for `copilot mcp add` with the real Copilot CLI (pinned) and for the Claude Desktop
    and Cursor JSON files in a temp `HOME` (no app needed: we own the write);
  - a target whose CLI is absent is shown as "not found", never an error log.
- **Generated sandbox setup is valid, per supported agent:**
  - `devcontainer.json` validates against the Dev Containers schema;
  - `docker compose config` accepts `compose.yaml`;
  - the Dockerfile builds in CI (real Docker) with the pinned `allmend` musl binary, its checksum
    checked;
  - no generated file contains a secret (a test greps for the variable *values* we set in the
    test);
  - the only host mount is the vault.
- **Sandboxed, no HOME, no network** (the product owner's case):
  - run `allmend mcp` and the CLI with `HOME` and the XDG folders pointing to an empty,
    **unwritable** location, a read-only root filesystem, and no network (`--network none`
    container, and `unshare -n` on Linux in the unit tier);
  - a scripted MCP client plays the agent;
  - assert: claims succeed and refuse as R-3.3.79 says, with two processes racing, one in the
    container and one on the host, on a Linux host;
  - assert: history records `agent:<name>` with its instance;
  - assert: `allmend watch --as agent:<name>` attributes a direct file edit;
  - assert: the Agents page data (`hold`, Waiting on you, the activity summary) reflects it;
  - assert: no error logs;
  - the Docker Desktop spike's result (locks, inotify) becomes a test on the macOS and Windows CI
    runners if their Docker supports it, else a documented manual smoke check.
- **App (vitest):** the Agents page from fixtures (each section, empty states, a stale claim, a
  waiting decision); the identity colour fallback; the Connect dialog steps; locales complete; axe
  checks; phone-width layout.
- **e2e (Playwright, desktop build, Linux, macOS, Windows):**
  1. connect Claude Code in a temp `HOME` (the real CLI), see "Waiting…";
  2. a scripted MCP client named by `--as` connects, and the panel turns "Connected";
  3. **the Agents page reflects an MCP agent's activity:** the client claims a task, creates a
     decision task blocking it, and completes another; the card shows Working on, Waiting on you 1,
     and "completed 1 task", live; Answer opens the decision; the Outcome is read back by the
     client's `get_task`;
  4. "Give this to an agent" assigns and copies the prompt;
  5. the Changes feed filtered to the agent shows task-aware wording;
  6. Disconnect restores the config.
  Web e2e: the Agents page without Connect.
- **Benchmarks:** §3.5 budgets on a generated vault with 5,000 agent changes in a week.
- **The slow suites** (both e2e, the image build, the smoke tests) run in the main session after
  the agents (CLAUDE.md "Commands").

## 6. Build steps

Pace: about 2–3 h of build and 1 h of verification per step (the project's pace so far). Every
step updates the spec and the catalogues, gates on its own, and raises the guide version only for
what it builds.

| # | Step | Estimate |
|---|---|---|
| 0 | Decisions (the queue position; the §Q answers), STATUS and the work file's order, the app-sync.md note (connect by URL; §Q11's tokens list joins Settings → Agents); verify the §2 sources marked (verify) for steps 1–3 | 1 h |
| 1 | Ship the CLI: sidecar in every bundle, the stable per-user copy, musl builds with checksums in release.yml; `allmend mcp --as`; presence; tests | 3.5 h |
| 2 | Connect engine (app/src-tauri): the targets table, detection per OS, plans as diffs or commands, the minimal JSON edit with backup, Undo and Disconnect, `connections.json`; real-CLI tests in a temp `HOME` | 4 h |
| 3 | Settings → Agents and the Connect dialog: choose how, name and access, review, connect, the live test, manage; the "Use `allmend` in my terminal" PATH button; 12 locales | 3.5 h |
| 4 | The Agents page, part 1: identity (`config.toml` `label`/`color`, the generated colour), the list, cards with Working on / Waiting on you / Stale / Assigned, claim mode, the sidebar badge; `HistoryFilter.actor` and the Changes filter by agent; "edited by" on notes | 3.5 h |
| 5 | "Give this to an agent", the ready prompt, the MCP prompt `work-on-task`, starter tasks offer; guide version 12 | 2.5 h |
| 6 | Core: the activity of a change (events, cache, properties, benchmarks); the Changes feed's task-aware wording | 4 h |
| 7 | Sandboxes (changed: bring your own sandbox, decision 2026-11-29-sandboxed-agents-mean-bring-your-own-…): the spike (docs/spikes/2026-11-30-sandbox-mounts.md: locks and change events across Docker Desktop and VM mounts), the lock that holds across them (decision 2026-11-30-writers-also-take-a-lock-directory-…), then "Check connection" and `allmend check`, the timer check for changes, `mount` in presence, the uid error and the sandbox help in the dialog | 5 h |
| 8 | The Agents page, part 2: today/week sentence, timeline, 7-day bars, live updates; the Recommended setup help page | 3.5 h |
| 9 | e2e journeys (desktop on three OSes, web), screenshots at three widths, the review loop over the changed units, the full gate, smoke | 3 h |

Total: about 33.5 h, all in the release.

Steps 1 and 6 can run in parallel. Step 2 depends on 1, 3 on 2, and 4 needs only 1's `--as`.
Step 7 depends on 1 and 3, and step 8 on 4 and 6.

If the release must be smaller, the cut line is after step 5 plus step 7. That keeps Connect,
sandboxed and direct, and the colleague view, at about 23 h, and the activity visuals (6, 8)
follow in the first update. The recommendation is to keep all of it: the visuals are the
"wow-factor".

**Later polish, not in the release:**

- the Claude Desktop `.mcpb` extension (§Q8);
- the Cursor deep link;
- more targets as table entries: Windsurf, Zed (each **(verify)**); sandboxes for OpenClaw,
  Hermes Agent and Goose;
- Claude Code hooks to attribute its direct edits without a watcher (§Q10);
- an opt-in shared `.mcp.json` in the vault (§Q2 (c));
- uploaded avatars;
- toasts (with notifications);
- review mode, triggers and approvals (their own proposals).

## Q. Questions for the user

1. **May the app write other apps' config files?** Options: (a) yes, per app, only after showing
   the change, with a backup, Undo and Disconnect; through the app's own command where it has one
   (Claude Code, Copilot CLI) *(recommended: this is the one-button experience asked for, and
   nothing is changed unseen)*; (b) only through other apps' own commands, and copy for the rest
   (Claude Desktop and Cursor would be copy-paste); (c) never: "Copy setup" only.
2. **Where does a terminal agent's direct (unsandboxed) setup go?** Options: (a) outside the
   vault: Claude Code's local scope (bound to the vault folder) and Copilot CLI's user config,
   named per vault *(recommended: the vault is synced, shared and maybe in git; a per-machine path
   doesn't belong there)*; (b) `.mcp.json` in the vault; (c) (a), plus an opt-in "Share this setup
   with the vault" later.
3. **Agent avatars:** Options: (a) the agent mark on a colour generated from the name, the colour
   changeable from a fixed accessible palette *(recommended: recognisable with no effort, and never
   confused with a person)*; (b) chosen from a set of icons; (c) uploaded images (later at the
   earliest: files and sizes to manage).
4. **Where do an agent's display name and colour live?** Options: (a) `config.toml`
   `[agents.<name>]` `label` and `color`, beside its claim mode, so every device and member sees the
   same *(recommended)*; (b) on the device only.
5. **Default agent names:** Options: (a) per app: `claude` (Claude Code), `claude-desktop`,
   `copilot`, `cursor`, editable before connecting *(recommended: short, and different apps are
   different agents on the page)*; (b) per app and device (`claude-laptop`), useful once vaults are
   shared, and (a) can be renamed then; (c) one `claude` for both Claude apps.
6. **Default access for a new connection:** Options: (a) "Can edit", with "Can only read" one click
   away *(recommended: an agent that can't write can't do tasks; history, Undo and the sandbox are
   the safety net)*; (b) read-only by default.
7. **Starter tasks:** Options: (a) offered by a button on the empty Agents page, never written
   unasked *(recommended: nothing appears in your files that you didn't ask for)*; (b) written into
   every new vault; (c) none.
8. **Claude Desktop extension (`.mcpb`):** Options: (a) right after the release; the release writes
   its config file *(recommended: same result now, less to build)*; (b) in the release.
9. **The `allmend` command in the terminal:** Options: (a) the app keeps its own copy for agents,
   and "Use `allmend` in my terminal" adds it to `PATH` on request, with Undo *(recommended)*; (b)
   add it to `PATH` automatically at install; (c) a separate CLI download only.
10. **Direct file edits by an unsandboxed agent** (Claude Code's Edit tool) show as "Another app"
    unless a watcher names it. Options: (a) say so honestly in the release, and in the sandbox run
    `allmend watch --as` so they are named; Claude Code hooks for the direct path later
    *(recommended)*; (b) also write a Claude Code hook in the release (it edits Claude Code's
    settings, one more file of another app).
11. **Live agent activity while the app is open:** Options: (a) the Agents badge ("1 question
    waiting") and live updates on the page, no toasts *(recommended; toasts come with
    notifications)*; (b) a toast when an agent completes a task or asks you something.
12. **Presence** ("Connected · last used 2 min ago") from a device-local file that `allmend mcp`
    updates, never synced or in history: Options: (a) yes *(recommended: it is device state like
    the sync status, and the connection test needs it)*; (b) no presence: the test waits for the
    agent's first write.
13. **Sandbox network:** Options: (a) only the agent's model provider, through a proxy allowlist
    shown and editable on the setup *(recommended)*; (b) the in-container firewall of Anthropic's
    reference container; (c) open network inside the container (filesystem isolation only).

## Q-a. Answers

- **Queue position:** in the first release, after the rename to Allmend, before the publishing
  pass (product owner, 2026-11-29: "I'd even go so far as saying it goes into the first release.").
- **Sandboxed is the recommended path** (product owner, 2026-11-29: "I always run agents
  sandboxed, because I don't want accidental actions outside the scope of what I am working on.").

## Built

- **Step 0** (2026-11-29): §2 checked against each target's own documentation, the targets table
  extended to the ten of §Q-a (VS Code "Copy setup" until its profile path is confirmed), its
  sandbox column made "in the user's own sandbox" (decision
  2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox-no-generated-sa),
  app-sync.md's note, the decisions.
- **Step 1** (2026-11-29): the bundles carry the CLI as a sidecar from `tauri.bundle.json`, built
  by `app/scripts/sidecar.ts` (decision 2026-11-29-the-desktop-bundles-carry-the-cli-from-a-bundle-only-tauri-c);
  the app copies it to the stable folder at each start, with `allmend-app.path` beside it
  (`app/src-tauri/src/cli_copy.rs`, R-3.6.74); static musl CLIs with SHA-256 sums in release.yml;
  `allmend mcp --as agent:<name>` (R-3.3.82); presence in `.allmend/local/agents/`
  (`crates/vault-core/src/vault/presence.rs`, R-3.3.83); `allmend add --gui` and the app's
  `--capture` hand-over (R-3.6.73; decision 2026-11-29-capture-requests-reach-a-running-app-over-loopback-with-a-to).
  The deb and rpm put `allmend` on `PATH` as `/usr/bin/allmend` (assumed, R-3.6.74; §Q9).
- **Steps 2 and 3** (2026-11-29): the Connect engine in `app/src-tauri/src/connect/` (the
  targets table as data, detection, plans as a diff or the exact command, minimal JSON/TOML/YAML
  edits with a backup, Undo, Disconnect, `connections.json`; R-3.6.75 to R-3.6.77), tested
  against the real Claude Code and Gemini CLIs in a temporary home and with real files for the
  rest; Settings → Agents, the Connect dialog, "Use in your sandbox", Copy setup, the live check
  and "Use `allmend` in my terminal" (R-3.6.78 to R-3.6.81); `claim`, `release` and `next` note
  presence (R-3.3.87). One button: Claude Code, GitHub Copilot (CLI and VS Code, one row: they
  share `~/.copilot/mcp-config.json`), Codex CLI (Linux, macOS), Gemini CLI, Claude Desktop,
  Cursor, OpenClaw, Hermes Agent, Goose; Copy setup: Codex CLI on Windows (its path unconfirmed),
  and any row whose program or file isn't found to be editable (decision
  2026-11-29-connect-edits-a-config-file-where-the-command-can-t-undo-and).

- **Step 7** (2026-11-30): the spike, kept in docs/spikes/2026-11-30-sandbox-mounts.md; the lock
  folder with a lease (R-3.3.7; decision 2026-11-30-writers-also-take-a-lock-directory-…);
  "Check connection" for a sandbox, `allmend check --code` (R-3.3.93, R-3.6.88; decision
  2026-11-30-check-connection-for-a-sandbox-is-a-handshake-through-two-fi); "Check for changes by
  other programs", the history-log tail and a metadata scan, Off to 30 s, default 2 s (R-3.6.87;
  decision 2026-11-30-the-app-also-checks-for-changes-on-a-timer); `mount` in presence and the
  card's note (R-3.3.83, R-3.6.82); the uid error (R-3.3.94); a save from a version history never
  had merges instead of failing (R-3.6.20). Q-7.1 warn, Q-7.2 offered not required, Q-7.3 name
  synchronized shares as unsupported: taken as recommended, assumed. No MCP tool for the check.

- **Step 4** (2026-11-30): identity in `config.toml` (`label`, `color`, the colour generated from
  the name; a minimal edit through `toml_edit` in vault-core, re-read on refresh; R-3.3.88; decision
  2026-11-30-agent-names-and-colours-are-edited-in-config-toml-in-place-t), `list_agents` and
  `set_agent` with their bridges (R-3.10.33, within the §3.5 budget, a test), the Agents page with
  its sidebar badge (R-3.6.82), `HistoryFilter.actor` and the Changes feed by agent (R-3.6.83),
  "Last edited by" on notes (R-3.6.84).

- **Step 6** (2026-11-30): the activity of a change in `crates/vault-core/src/history/activity/`
  (R-3.3.95: events from the record's two versions, tasks matched by the merge's own matcher run
  two-way, `merge::match_tasks`), cached per UTC day in `.allmend/local/activity/` (R-3.3.96;
  decision 2026-11-30-activity-is-computed-per-change-from-its-two-versions-cached), within the
  budget (a test); `ChangeEntry.events` with the blocker's title and `asks` looked up when listed
  (R-3.10.35; "Waiting on you"'s rule, one helper); the Changes feed's task-aware lines in 12
  locales, at most 5 per change (R-3.6.89). Beyond §3.5's list: `removed`, `edited`, `due` (06's
  example) and `released`, so no task change is silent. Confirmed by the owner (2026-11-30): "asks"
  from the vault now, 5 lines per change, the cold budget 400 ms (parsing alone takes about 210 ms).

- **Step 8** (2026-11-30): `Session::agent_activity` (R-3.10.37; per agent and local day: completed,
  created, notes edited, asked; the week from `week_start`; 15 ms warm for 5,000 changes in a debug
  build), `agentActivity` and `agentReads` across both bridges; the Agents page's band and each
  card's today and this week with counts that open the timeline (R-3.6.91), the timeline in a
  disclosure, reusing the Changes feed's entry, with reads per task (R-3.6.92), the 7-day bars with
  their summary and table (R-3.6.93), polite live notices at most once per 30 s per agent
  (R-3.6.94), and the Recommended setup page at `#/help/agents` (R-3.6.95); 12 locales; a typed
  `useRichT` for sentences with buttons in them. Assumed (spec markers): the timeline's place and
  limit, the bars' design, the help page's place and content.

- **Step 9** (2026-11-30): e2e journeys through the real core (app/src/test/e2e/agentsActivity.e2e.ts):
  an agent's completion with the real `allmend done --as` worded in the Changes feed, counted in the
  band, the card and the bars, and on its timeline; a read on the timeline; Settings' read-log
  switch and Forget on the device's files; the Recommended setup page from Settings and by its
  address (desktop and web); screenshots at three widths in both themes (steps 6 and 8). Test build
  3c. The desktop suite on macOS and Windows runs in CI (check.yml), which needs the owner's push.

## Q-a. Answers

Product owner, 2026-11-29: "Agree with everything." Every recommended answer in §Q; the full scope
(activity visuals included); in the first release. Connect targets (one button): Claude Code,
GitHub Copilot CLI, OpenAI Codex CLI, Gemini CLI (these four also "Run sandboxed", recommended),
Claude Desktop, Cursor, VS Code, OpenClaw, Hermes Agent, Goose; "Copy setup" for any other MCP
client; local first, cloud agents by URL after app sync. Decision: 2026-11-29-agents-in-the-app-ship-in-the-first-release-local-agents-fir.md

**Changed (2026-11-29):** sandboxed agents are bring-your-own-sandbox; the generator and the
network proxy are out of the first release; step 7 shrinks to the mount spike plus "Use in your
sandbox" (decision 2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox-no-generated-sa.md).
