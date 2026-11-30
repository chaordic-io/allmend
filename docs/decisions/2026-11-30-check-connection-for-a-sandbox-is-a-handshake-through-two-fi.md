---
title: Check connection for a sandbox is a handshake through two files in the vault
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [agents, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.93, R-3.3.94, R-3.3.83, R-3.6.88, R-3.6.82]
tests:
  - crates/vault-core/src/vault/probe/tests.rs (r_3_3_93_a_shared_mount_passes_every_line, r_3_3_93_a_lock_that_does_not_cross_the_mount_fails_its_line, r_3_3_93_an_event_the_app_never_sees_fails_its_line, r_3_3_93_another_folder_or_an_old_code_is_said_so, r_3_3_93_a_cancelled_check_stops_the_app_s_side, r_3_3_93_without_the_app_the_sandbox_says_what_it_can, r_3_3_93_a_vault_the_sandbox_may_not_write_is_said_so)
  - crates/vault-core/src/vault/fs/native.rs (r_3_3_93_a_held_lock_is_refused_once_and_a_free_one_let_go, r_3_3_94_files_of_another_user_are_told_apart, r_3_3_94_a_lock_file_refused_by_another_users_folder_says_how_to_fix_it)
  - crates/vault-core/tests/vaultio/watcher.rs (r_3_3_93_a_sandbox_check_s_event_is_a_probe_and_no_change)
  - crates/vault-cli/tests/check.rs (the CLI against the app's side with a real watcher; the uid error)
  - app/src-tauri/tests/core_bridge.rs (r_3_3_93_a_sandbox_check_crosses_the_bridge)
  - app/src/shell/views/ConnectDialog.test.tsx, app/src/shell/agents/AgentsView.test.tsx
  - app/src/test/e2e/sandboxCheck.e2e.ts (desktop)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The step-7 build brief, from spike 7's recommendation 1 (docs/spikes/2026-11-30-sandbox-mounts.md)
and the owner's decision 2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox-no-generated-sa
("Check connection" in "Use in your sandbox"). The app cannot reach into a sandbox, so the check
has to meet the sandbox where both can write: the vault.

## Decision

- `allmend check --vault <folder> --code <code>` in the sandbox, the app's Connect dialog on the
  host; they talk through `.allmend/local/probe/<code>.app.json` and `<code>.sandbox.json`, each
  written by one side only, moving through phases (`vault_core::vault::probe`). Being under
  `.allmend/local/`, they are never listed, synced, watched or recorded.
- The change event is a file in the vault's root named `.allmend-tmp-probe-<code>`, created and
  removed by the sandbox: its temporary-file marker keeps it out of every listing and of history,
  and the watcher reports it as `WatchEvent::Probe` before it skips it.
- The locks are tried both ways without waiting (`NativeFs::try_lock_once`: `File::try_lock` on
  `write.lock`, `mkdir` of `write.lock.d`), each while the other side holds the real lock
  (`with_lock`). "Locks shared" is the lock folder refused both ways; the kernel lock is reported
  beside it, since decision 2026-11-30-writers-also-take-a-lock-directory-… the folder is
  what makes the lock hold.
- "Files owned by you": the sandbox could open `write.lock` for writing, and (Unix) its file of the
  check has the owner of the app's file. The same ownership test gives the CLI's and MCP's
  write errors their fix (R-3.3.94).
- No MCP tool `check_connection`: adding one changes the agent guide's text and hash, every tool
  list and the remote server's tools, for a one-off a sandboxed agent can run as a command.
- The dialog remembers each finished check on the device (local storage, `sandbox-checks`,
  at most 50), so the agent's card can say "Connection not checked" or what it found.

## Alternatives turned down

- The app holding the write lock for the whole wait (the spike's first sketch): every write of
  the app and of other agents would wait up to 10 minutes. The lock is held only while the other
  side tries it (at most 10 s).
- A socket or loopback port between the sandbox and the app: crosses the VM's network boundary,
  needs the sandbox's network, and the app's capture port is for this machine only.
- Remembering checks in the vault (`.allmend/local/`): the card's note is about this device; the
  UI's device settings already hold such state.

## Conventions taken during the build

- Codes: six characters of `ABCDEFGHJKLMNPQRSTUVWXYZ23456789`, typed in any case.
- Waits: 10 s per step, the event 2 s from the sandbox's ready, a code 10 minutes, polling 50 ms
  (CLI and app's thread) and 1 s (the dialog).
- `allmend check` exits 0 when all four pass, 1 otherwise, 2 for a code that isn't one, 3 when
  the folder is no vault.
- The card's note shows for `fuse` and `9p` only: on macOS and Windows hosts presence is
  `unknown` for an agent on the host itself, which is no sandbox.
