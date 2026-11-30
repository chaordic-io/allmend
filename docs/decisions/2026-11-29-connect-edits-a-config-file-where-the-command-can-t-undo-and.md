---
title: 'Connect edits a config file where the command can''t undo, and one Copilot file serves Copilot CLI and VS Code'
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, agents]
spec: [R-3.6.75, R-3.6.76, R-3.6.77]
tests: [app/src-tauri/src/connect/engine_tests.rs, app/src-tauri/src/connect/json_edit.rs, app/src-tauri/src/connect/yaml_edit.rs, app/src-tauri/src/connect/format.rs, app/src-tauri/tests/connect_cli.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 2 of docs/proposals/agents-in-the-app.md (the Connect engine). The proposal's convention is
"where the app has its own command, we run that command instead of editing its file" (§3.2 step
4), and its targets table lists `codex mcp add` (no `remove` documented) and `code --add-mcp`
(no remove, and VS Code's profile `mcp.json` path per OS not confirmed). Step 0 found that
VS Code's agent mode also reads `$COPILOT_HOME/mcp-config.json`, Copilot CLI's own file.

## Decision

- A row uses its own command only when the command can both add and remove (Claude Code, Gemini
  CLI with `-s user`, OpenClaw with `mcp set`/`mcp unset`). Otherwise Connect edits the file in
  both directions, so connecting and disconnecting go through one mechanism that the tests
  exercise with real files: Codex CLI's `config.toml` (`toml_edit`, which keeps the rest of the
  file as written), Claude Desktop's and Cursor's JSON, Hermes Agent's and Goose's YAML.
- GitHub Copilot is one row, "GitHub Copilot (CLI and VS Code)": Connect edits
  `$COPILOT_HOME/mcp-config.json` (default `~/.copilot/mcp-config.json`, `mcpServers`, `type:
  "local"`), which both read, so it works where only VS Code is installed and no `copilot`
  program exists to run. VS Code's own profile `mcp.json` is not touched.
- Detected by `copilot` or `code` on `PATH`, or `~/.copilot/`.
- JSON is edited by a small span-aware editor of our own (`connect/json_edit.rs`) that replaces
  or inserts one member and leaves every other byte; YAML by lines inside the one top-level block
  mapping, then parsed back with `yaml-rust2` and compared with the original data plus the entry,
  refusing anything else. JSON with comments is refused (Copy setup is offered).

## Alternatives turned down

- `codex mcp add` to connect and a TOML edit to disconnect: two mechanisms for one row, and the
  add path untestable here without the Codex CLI.
- `copilot mcp add`/`remove`: needs the `copilot` program, which a VS Code user may not have;
  the file is small and holds only MCP servers, so editing it carries little risk.
- `code --add-mcp`: no remove, and Disconnect would need the profile path nobody has confirmed.
- Re-serialising the whole JSON or YAML file with serde: loses the user's formatting, key order
  and comments in YAML, which the proposal rules out ("keeps the rest of the file byte for byte").
- A full YAML round-trip library: none in the dependency tree keeps formatting; the line edit plus
  a semantic check is small and refuses what it can't do safely.

## Conventions taken during the build

- Commands run at most 60 s, with their program's folder added to `PATH` (npm-installed CLIs
  start through `node`).
- The server name is `allmend-<vault slug>`; a second vault with the same slug on the same row
  gets `-2`, `-3` … from `connections.json`.
