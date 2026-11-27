---
title: 'Session re-reads: stamps only for refresh, with ctime and file identity'
date: 2026-11-26
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [session, sync]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.1, R-3.3.44, R-3.4.22]
tests: [crates/vault-core/src/session/tests.rs only_refresh_trusts_an_unchanged_stamp, refresh_reads_every_file_a_tool_rewrote_even_with_its_old_modification_time, a_write_against_content_changed_under_the_same_stamp_succeeds, crates/vault-core/src/sync/tests.rs r_3_4_22_an_unchanged_file_is_not_read_again_by_the_next_scan, r_3_4_22_a_stamp_without_ctime_or_identity_never_spares_the_read]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review findings vault-core-session#1 and #2 (review run 3): the session skipped any file whose size
and modification time matched the last read, for `reload` and `file_changed` alike. Sync tools and
restores set the modification time to the source's, so a same-size change could be missed for
good, and R-3.10.1 still said `reload` re-reads everything.

## Decision

- `Session::reload` reads every file (R-3.10.1 as written). `file_changed` always reads the files
  it is told about; the content hash still spares the parse. A write's retry after a failed
  compare-and-swap, and its check of the caller's expected rev, read the file.
- `Session::refresh`, used before each request by the stdio MCP server (R-3.3.44), skips a file
  whose stamp is settled and unchanged.
- A stamp is size, modification time, and on Unix the status-change time (`ctime`, which no
  program can set back) and `(dev, ino)`. It is settled once the later of the two times is 2 s
  old (the coarsest common timestamp granularity). Off Unix it falls back to size and
  modification time.
- The sync scan (R-3.4.22) also skips reading a synced file whose settled stamp is the one it had
  when it last hashed to its base, but only when the stamp has a status-change time or a file
  identity. Off Unix every file is read on each scan: a missed same-size rewrite there would never
  be pushed, while `refresh` only serves one request from a stale read. (Extended by review
  finding delta1#3.)

## Alternatives turned down

- Always hashing every file before each request: correct, but reads a whole vault per MCP request.
- Trusting stamps for `reload` and `file_changed`: misses changes delivered under an old stamp,
  which nothing then recovers.
