---
title: 'A live session''s writes carry co-authors and a session id through a write_live_note op, a vault scope and PushedBy'
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, history]        # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.177, R-3.9.14, R-3.3.9, R-3.3.12] # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/history/tests.rs, crates/vault-core/src/session/tests/live_writes.rs, crates/vault-core/src/sync/tests/coauthors.rs, crates/allmend-server/tests/db/cases/agent_attribution.rs, crates/allmend-server/tests/db/cases/isolation.rs, app/src/shell/editor/liveSession.test.ts, app/src/shell/changes/group.test.ts, app/src/shell/changes/ChangesView.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/22            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/22 (proposal app-sync §3.15, §Q16 (a), answered (a) by the product owner): a live
session's writes name everyone who wrote in them ("ana and sam"), and the Changes feed undoes a
session as a whole. The design was set in assumption A137
(docs/decisions/2026-12-23-task-app-sync-22-also-owns-the-vault-and-session-history-wri.md); this
records how it reaches the code.

## Decision

- **History:** `ChangeRecord` gains `coauthors` (`user:` actors, sorted, each once) and `session`
  (1 to 128 of `A-Z a-z 0-9 . _ : -`, the characters of a client change id), both left out when
  empty, so old readers keep them as unknown fields. `history::Coauthorship` is the one rule for
  what they may hold. Compaction keeps the union of a run's co-authors (but its own actor) and
  the session when the whole run shares one.
- **The app's write:** a new op, `write_live_note` (`Op::WriteLiveNote`), is `write_note` plus
  `session` and `coauthors`. The session passes them with that one write
  (`Vault::write_credited`, through `Session::write_note_credited`), so a write that merges onto a
  newer text names them too, while a version found on disk (`external`), the core's own writes and
  an agent's never do. (First built as a vault-wide `Vault::coauthorship_scope`, like
  `agent_details_scope`; abandoned in review because every clone of the vault shares it, so a write
  from another thread during the scope, a sync merge or another command, took the session's
  credit.)
- **The push:** `wire::PushedBy` (actor, co-authors, session) replaces the bare actor of a push:
  `SyncTransport::push_by` / `AsyncTransport::push_by`, with `push_as` kept as a wrapper. The
  client works out each op's `PushedBy` from the history chain from the file's base to what it
  pushes (every co-author of it, the newest session), and groups pushes by the whole `PushedBy`.
  `wire::Change` gains the same two optional fields. `sync::pushed_coauthors`, built on
  `history::Coauthorship::new` (which owns the shape and the order) plus the refusal of any credit
  on an agent's change, is what the server and `MemoryServer` apply; `allmend-server` also checks every co-author is a member of the
  grant's vault (`Db::all_members`, one static query per co-author).
- **The editor:** the writer puts a random id in the session's Yjs document (a `session` map) when
  it seeds it, so a follower who takes over writes under the same id; each page counts the people
  whose `UPDATE`s reached it while it was writer or follower as co-authors.
- **The feed:** `ChangeEntry` carries both; the app groups a session's entries (per vault and
  session) wherever they fall, and Undo session sends exactly their ids to `undoChanges`.

## Alternatives turned down

- A `session`/`coauthors` field on `write_note`: every `Op::WriteNote` literal would change,
  including ones in crates/vault-core/src/search and the app's test fakes outside the task's paths;
  a new op flows through every core (wasm, desktop, CLI) with nothing else touched.
- A session id sent in the relay's RESET message: a follower joining later, or one promoted to
  writer, would not have it; the document carries it to everyone who holds it.
- Co-authors from presence (everyone with the note open): names viewers and people who typed
  nothing (A137 turned this down too).
- Changing `push_as`'s signature at every call site: the bundle `PushedBy` keeps grouping, holding
  back a refused agent and the body size check one comparison each.
- Membership checked in one `IN (...)` query: the repository keeps its SQL static; at most 64
  co-authors.
