---
title: 'Web links in task titles open through a shell command; the member''s role is cached in the local sync state'
date: 2026-11-28
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, sync]             # one or two of the spec's areas, e.g. invoicing
spec: ["3.6", "3.10", "3.3", "3.4"]  # the docs/SPEC.md section(s)
tests: ["app/src-tauri/src/remote.rs: r_3_6_13_only_http_and_https_web_links_are_opened", "app/src-tauri/tests/core_bridge.rs (open_web_link)", app/src/shell/tasks/TitleLinks.test.tsx, "crates/vault-core/src/sync/tests.rs: r_3_3_72_a_round_keeps_the_role_the_server_last_reported", "crates/vault-core/tests/syncclient/e2e.rs: r_3_3_72_a_viewer_learns_its_role_and_leaves_the_guide_refresh_to_an_editor", "crates/vault-core/src/vault/tests.rs: r_3_3_72_a_viewer_s_synced_vault_keeps_its_older_guide_block"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building two product decisions of 2026-11-28 needed two technical choices no rule settled:
links in a task title open on a click, a web address in the browser
(docs/decisions/2026-11-28-links-in-a-task-title-open-on-a-click-the-rest-of-the-title-.md), and a
viewer's device skips the `AGENTS.md` guide refresh
(docs/decisions/2026-11-28-morning-answers-notes-tree-projects-agents-md-print-licences.md, item 7).
The desktop shell had no way to open a web address (the editor's Ctrl+click opens only notes,
tasks and files), and the core did not know the member's role.

## Decision

- **Web links.** The desktop shell gets one command, `open_web_link(url)`, which accepts only an
  absolute `http` or `https` URL with a host and hands it to the system opener the shell already
  uses for attachments (the `open` crate, behind `FileOpener`, which tests replace). The UI's
  platform adapter calls it as `openWebLink`; the web build opens a new tab with
  `noopener,noreferrer`. The core's `TitleMark` carries the link as `resolve_link` takes it
  (`link: {kind, syntax, target}`, absent on a tag), so the UI knows a web link from a note link
  without parsing anything (E12) and resolves the others through the core. (SPEC R-3.6.13,
  R-3.10.13.)
- **The role.** The sync client asks `GET /vaults/{id}` for the caller's role at the start of each
  round and keeps it in `.mimirbase/local/sync/state.json` (`role`), the local, unsynced sync
  state; it never reaches a vault file, and membership stays the server's (CLAUDE.md). A server
  that can't be reached fails the round as the pull would; any other refusal (an agent token,
  which that route does not take) or an unknown role name keeps the last stored role.
  `Vault::refresh_agents_guide` skips the write when the stored role is `viewer`; no stored role
  refreshes as on a local vault. (SPEC R-3.3.72, R-3.4.21.)

## Alternatives turned down

- `tauri-plugin-opener` for web links: already turned down for attachments (34 more crates for
  features the app does not use, app/src-tauri/Cargo.toml); the `open` crate opens URLs too.
- `window.open` in the desktop webview: Tauri does not hand new windows to the system browser,
  and the shell would not check the scheme.
- Letting the UI tell a web address from the target's text alone: the core already knows the
  link's kind; reading it there keeps one implementation of the format.
- Adding the role to a sync endpoint (`/head`, `/manifest`): a change to the sync API for one
  advisory value, when `GET /vaults/{id}` already answers it.
- Learning "can't write" from a refused push: a viewer that never pushes would never learn it, and
  the refresh itself would be the refused write.
- Keeping the role in `.mimirbase/config.toml` or another synced file: roles never live in vault
  files.

## Conventions taken during the build

- A web link of another scheme (`mailto:`, `file:`) in a title stays marked text that edits on a
  click (assumed 2026-11-28, confirmed by the owner 2026-12-08; R-3.6.13).
- An unresolved title link opens nothing, as the editor's Ctrl+click does.
- A failed `openWebLink` shows the attachments' "Couldn't open {name}. {reason}" toast with the
  address as the name.
