---
title: The app also checks for changes on a timer
date: 2026-11-30
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.87, R-3.10.1, R-3.3.13, R-3.6.20]
tests:
  - app/src-tauri/src/changes/tests.rs (r_3_6_87_another_allmend_process_s_write_reaches_the_app_without_the_watcher, r_3_6_87_a_direct_edit_and_a_deletion_are_found_by_the_scan_and_recorded_once, r_3_6_87_the_setting_defaults_to_two_seconds_and_off_stops_the_checks, r_3_6_87_a_slow_scan_stretches_the_interval_up_to_a_minute_and_back, r_3_6_87_the_running_app_applies_a_changed_setting_at_once, r_3_6_20_an_edit_in_another_editor_the_app_never_noticed_is_kept_with_the_app_s_save, r_3_6_20_overlapping_edits_the_app_never_noticed_keep_both_in_a_conflict_callout)
  - crates/vault-core/src/history/tail.rs (r_3_6_87_names_the_files_of_records_appended_since_the_last_look, r_3_6_87_a_rewritten_log_names_what_may_be_new)
  - crates/vault-core/src/vault/scan.rs (r_3_6_87_names_added_changed_and_removed_files_once, r_3_6_87_skips_what_the_watcher_skips; scan_of_many_notes, ignored: the measurement)
  - crates/vault-core/src/session/tests.rs (r_3_6_20_a_save_from_an_unrecorded_version_merges_with_another_editor_s_change)
  - app/src/shell/views/AgentsSection.test.tsx (R-3.6.87)
  - app/src-tauri/tests/core_bridge.rs (r_3_6_87_the_change_check_setting_crosses_the_bridge)
superseded-by:               # set later: the file of the decision that replaced it
---

Extends docs/decisions/2026-11-30-the-watcher-reports-what-changed-on-disk.md.

## Trigger

Spike 7 (docs/spikes/2026-11-30-sandbox-mounts.md): the app learns of other programs' writes only
through its file watcher, and Docker documents that change events don't cross some mounts (WSL 2
with the vault on a Windows drive); the spike's recommendation 2 was to tail the history log
every 2 seconds. The product owner, 2026-11-30, three times:

- "the 'every 2s' should again, probably be a setting in settings?"
- "I guess that will also catch direct changes to markdowns by any process?" (it must: tailing
  the log catches only Allmend's own writes).
- "I should be free to open a note in any markdown editor if I want to. So even if we don't catch
  the changes, at the very least, it should not break anything."

## Decision

- **Two checks, every interval, besides the watcher** (`app/src-tauri/src/changes.rs`,
  `Poller`, run in each open vault's watcher thread):
  - the history log's new records (`vault_core::history::tail::LogTail`, through
    `Fs::read_from` from where it last read; a log rewritten by compaction is read again and
    names the records no older than the newest it had seen), which covers the CLI, `allmend
    mcp` and an `allmend watch --as` inside a sandbox;
  - a scan of the vault's files by size and modification time
    (`vault_core::vault::scan::Scan`), skipping what the watcher skips (`is_watch_ignored`),
    symbolic links and names that are no vault path, reading no content; it covers editors,
    scripts and an agent's own file tools.
- **Each file either names is taken in exactly as the watcher takes it in**: `Vault::observe`
  as `external` (under the vault's write lock, so a change the watcher saw too is recorded
  once), then the shell's `take_in` (`Session::changed_files`), which tells the UI only what the
  session now holds differently. A file neither on disk nor known to history (a note no Allmend
  process wrote, deleted by another program) is still passed on, so a session that holds it lets
  go of it.
- **A setting of the device**: "Check for changes by other programs", Off or every 1, 2, 5, 10
  or 30 seconds, default 2 (the owner's choice of a setting; the values and the default are the
  spike's interval and its neighbours). Kept with the UI's other device settings (local
  storage), given to the shell at start (`agents_set_change_check`) and applied at once; Off stops
  both checks. The first check after the start, or after turning it on, takes stock only.
- **Back-off**: a check that takes more than a quarter of the interval doubles it, up to 60 s; a
  fast one (an eighth or less) halves it back toward the setting; logged at debug.
- **Measured** (release build, this machine, btrfs, warm cache, notes in folders of 100, the
  median of 5 scans with nothing changed): 10,000 notes 17 ms, 100,000 notes 232 ms. At the
  default 2 s, 100,000 notes stay under the quarter (500 ms); at 1 s the back-off takes it to 2 s.
- **Saves never break because nothing noticed** (R-3.6.20): the editor's save merges onto the
  newer text from the version it was made from. That version was taken from history only, so a
  note no Allmend process had written yet (any note of a folder opened as a vault), changed by
  another editor, made every save fail as a conflict, again on every retry. Now the base is
  history's copy, else the version the session holds when it is that one
  (`Session::write_note`, `base_of`), and a session that takes in another program's version
  keeps the one it held in history first (`Session::changed_files`), for a save made from it. A
  version neither has (a hash that was never read) is still a conflict.

## Alternatives turned down

- **The log tail alone** (the spike's recommendation as written): misses every direct edit, which
  is what the owner asked about.
- **Hashing every file each interval**: reads the whole vault every 2 s; size and time find the
  candidates, and only those are read.
- **A fixed interval**: the owner asked for a setting.
- **Turning the watcher off where the scan runs**: the watcher is immediate where events work;
  both run, and recording under the lock makes them agree.
- **Reporting a scan's change to the UI without `observe`**: a direct edit would never be
  recorded in history (no Undo, no attribution) on a mount without events.

## Conventions taken during the build

- The check runs in the watcher thread of each vault (one thread, no new one), at most every
  200 ms of the thread's loop.
- The log tail also names the records the checks themselves made; `observe` and `changed_files`
  find nothing new in them, so they cost a re-read of those files and tell the UI nothing.
- A change within the file system's time resolution that keeps the size is missed by the scan
  until the next change; the watcher and the log tail usually have it.
