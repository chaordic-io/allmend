---
title: Connect checks whether this user may write a config file with access(2)
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, agents]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.76, R-3.6.77, R-3.6.81]
tests: ["app/src-tauri/src/connect/engine_tests.rs: r_3_6_76_a_file_or_folder_this_user_cant_write_is_copy_setup_though_its_write_bits_are_set", "app/src-tauri/src/connect/terminal.rs: r_3_6_81_a_profile_this_user_cant_write_is_shown_not_written_though_its_write_bits_are_set", "app/src-tauri/tests/core_bridge.rs: r_3_6_77_connect_changes_nothing_when_the_records_cant_be_saved"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding app-shell#2: `writable()` in `connect/engine.rs` read only the permission bits
(`Permissions::readonly()`, true on Unix only when no write bit is set at all). A `~/.codex` that
`sudo codex` made (root's, mode 0755) therefore got a Connect button, and Connect then failed with
a raw "Permission denied" where R-3.6.76 promises Copy setup with reason `readOnly`. Finding
app-shell#3: Connect changed the other app before the records were saved, so a records folder
that can't be written left a connection with no record.

## Decision

On Unix, a file the connect engine would replace counts as writable only when, besides the
permission bits, `access(2)` with `W_OK` allows this user to write the file (when it exists) and
its folder (or, for a folder still to be made, the nearest one that exists). The check is
`rustix::fs::access`, a safe call (the workspace forbids unsafe code); `rustix` 1.1.6 with `fs`
is a Unix-only dependency of the app shell, already in the lockfile at that version through
`vault-core` (see the 2026-11-25 vault IO decision), so nothing new enters the build. On Windows
the read-only attribute stays the check. The same check runs on `connections.json` before a
change (Connect, Disconnect, Undo, Forget) touches another app, so a records file that can't be
saved refuses with `io` before anything changes.

## Alternatives turned down

- Comparing the file's owner and mode with the current user's ids: needs the user's ids and
  groups (unsafe `libc` calls or another dependency), and misses ACLs and read-only mounts, which
  `access(2)` answers.
- Probing by creating a temporary file in the folder: writes into another app's config folder
  while only planning, which its file watchers may see.
- Saving the records unchanged before changing the other app: writes `connections.json` on every
  change, refused ones included; the access check finds the same unwritable folder without
  writing.
- Rolling back the other app's file when the save fails afterwards: a command-based Connect
  can't be rolled back, and the remaining case (a disk that fills between the check and the
  save) is not covered by the check either way.
