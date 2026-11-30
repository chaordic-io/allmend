---
title: The watcher reports what changed on disk
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format, sync]         # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.13, R-3.10.1]
tests:
  - crates/vault-core/tests/vaultio/watcher.rs (r_3_10_1_writes_through_a_vault_are_reported_not_recorded, r_3_3_13_the_watchers_own_reads_are_not_changes)
  - crates/vault-core/src/vault/tests.rs (r_3_10_1_observe_reports_what_is_on_disk_whoever_recorded_it)
  - crates/vault-core/src/session/tests.rs (r_3_10_1_changed_files_names_what_the_session_now_holds_differently, r_3_10_1_changed_files_still_names_the_others_when_one_read_fails)
  - crates/vault-core/src/vault/watch.rs (r_3_3_13_only_a_close_after_writing_counts_among_accesses)
  - crates/vault-cli/tests/sync_e2e.rs (r_3_3_65_watch_is_silent_on_another_allmend_process_s_write)
  - app/src-tauri/src/core.rs (r_3_10_1_take_in_reports_other_processes_writes_and_not_its_own)
  - app/src-tauri/tests/core_bridge.rs (r_3_10_1_another_processs_claim_reaches_the_session_and_the_ui)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The desktop e2e `app/src/test/e2e/agentsPage.e2e.ts` (2026-11-30): an agent claimed a task with
`allmend claim --as agent:scout`; the Agents page's card showed "Last change now" (history is
read fresh) but listed the task under Assigned, not Working on. The app's index still held the
pre-claim note. Root cause: the watcher emitted `WatchEvent::FileChanged` only for changes it
recorded itself. The CLI and `allmend mcp` run as their own processes and append their own
history record before the watcher looks, so the watcher saw no difference from history, recorded
nothing and reported nothing. The app never re-read the file. That breaks R-3.10.1 and the live
view of agents' work.

## Decision

The watcher reports what changed on disk. Recording a change in history and notifying readers
are separate jobs:

- `Vault::observe(path, actor)` records an outside change as before (`record_external` is now
  a wrapper over it). It returns an `Observed { path, hash, change: Option<ChangeRecord> }` for
  every path on disk or known to history. `observe_all` does the same for the whole vault
  (after an overflow). `WatchEvent::FileChanged.change` is now `Option<Box<ChangeRecord>>`:
  `None` when a vault had recorded the change already.
- Readers filter out what they hold already. `Session::changed_files(paths)` re-reads like
  `file_changed` and returns the paths the session now holds differently: a note whose hash
  differs or that came or went, or an attachment that came or went. The desktop shell's
  `take_in` tells the UI about those, plus every change the watcher recorded (as before). The
  app's own writes, read as they are made, cause no UI reload.
- `allmend watch` prints and triggers sync only for recorded changes, as before.
- The watcher subscribes to content events only (`EventKindMask::CORE | ACCESS_CLOSE`) and
  ignores access events other than close-after-write. Otherwise its own reads (file opens,
  folder listings, which inotify reports by default in notify 9) were checked again every
  debounce interval, forever. That busy loop already existed but was invisible while unrecorded
  files went unreported, and it is what earlier tests described as "opening a fresh folder
  reports untouched files in subfolders".

## Alternatives turned down

- The watcher compares against a "last seen" hash per path instead of history: a second record
  of the same thing, kept in memory, wrong after a restart, and it duplicates what the session's
  index already knows.
- The CLI/MCP signal the app (a socket, a marker file): another channel to keep working on every
  platform, and it would miss other vault writers (a second app instance, a sync client).
- `take_in` calls `Session::refresh()` on every batch: stats every file in the vault per event.
- Changing `Session::file_changed`'s return type: 23 call sites, most of them not interested.

## Conventions taken during the build

- A path that is neither on disk nor known to history (a temporary file renamed away before the
  check) is not reported.
- `take_in` also reports every attachment in a batch: the session keeps no attachment's content,
  so an attachment another process rewrote in place and recorded (a sync pull, an undo) would
  otherwise reach neither `changed_files` nor the recorded changes, and the open file page would
  keep the old bytes. An app's own attachment write then costs one refetch.
- `observe_all` reports every path history has a record of, removed ones too, as `observe`
  does: a file another process removed and recorded during an overflow is reported gone.
