---
title: 'Live co-editing: presence on the event stream, the relay, Yjs sessions in the editor, the outside-edit bridge, attribution, e2e with two browsers (step 14)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server, crates/vault-core, app/src, app/package.json, app/package-lock.json, Cargo.lock, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/08, app-sync/13] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [app/src/test/e2e/coEditing.e2e.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T22:33:52.383Z'
base: 7ee3a41af3dcf374669f7375dad2022ec3d579b2
built: '2026-12-22T23:48:56.162Z'
built-tree: d04ff7f3bba0d155f76b8059c87269222ab1168e
units: [app-ui, app-ui-core, app-ui-editor, dependencies, vaultd, vaultd-db, vaultd-http]
blocked-by:
---

## Brief

Build step 14: §3.15 "Live co-editing, only when two people have the same note open", with §Q14 (a)
(as its own step after the others) and §Q15–§Q16 (a) (presence for members, which a person can turn
off). Presence on the vault's event stream; the relay; Yjs sessions in the editor; the bridge for
edits from outside the editor with property tests (never lose an edit); attribution; twelve
catalogues; e2e with two browsers. A new dependency (Yjs and its CodeMirror binding) goes through the
supply-chain checks (`make app-licences`, `npm audit`) and a decision.

Read first: docs/proposals/app-sync.md (accepted; every §Q answered in "Q-a. Answers"), its
§5 "Tests and verification" and §3.14 "Spec changes in the build steps", CLAUDE.md, and the
decisions of 2026-12-19 and 2026-12-21 on app sync (`discipline decisions search app sync`).
Already built: step 8 (async `AsyncTransport`/`SyncClient::sync_async`, `block_on`; commit dab4780)
and step 3 (server: session cookie R-3.8.17, `POST /client-errors` R-3.8.18, `[web] dir`
R-3.8.19; commit b7c921b). Update the spec where behaviour changes, record conventions as decisions
or in "Built", and mark anything the proposal says "(verify)" that you could not verify as an
assumption (`discipline assumptions add`).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

- Acceptance: app/src/test/e2e/coEditing.e2e.ts (Chromium and WebKit, two browsers, a real
  server and store): both see each other and "Editing live with …", what each types shows in
  the other, an agent's `create_task` comes into both, the server's file holds all of it, and
  leaving the note ends the presence; the server logs no error.
- Server: crates/allmend-server/src/live.rs unit tests and a proptest (a message cut into
  notification parts comes back whole); crates/allmend-server/tests/db/cases/live.rs on SQLite
  and Postgres (presence reaches members' live streams only, the relay reaches the note's other
  editors, agents never join, a closed stream ends the presence, nothing crosses vaults, two
  replicas share presence and a chunked relay); http/sync.rs: plain streams hear no live events.
- App: core/sse.test.ts (SSE reader, fast-check over chunking); core/live.test.ts (the live
  hub: stream, heartbeat, relay order, failures end the session, sharing off, following the
  vault's sync); shell/editor/liveText.test.ts (fast-check: the bridge never drops a character
  of either side); shell/editor/liveSession.test.ts (two editors through an in-memory relay:
  both see both, the writer writes, outside changes kept, per-user undo, follower's unwritten
  typing saved at the end, nothing written twice, writer hand-over, a fast-check property over
  outside changes on any line); shell/editor/LiveHere.test.tsx (the note line, the tree's
  description, the Settings switch).

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

Spec: R-3.6.176 to R-3.6.178, R-3.9.15 to R-3.9.18, docs/spec/04-sync.md "Live co-editing",
06-ux "Sharing UX". Decision: docs/decisions/2026-12-22-live-co-editing-uses-yjs-and-y-codemirror-next-opt-in-live-e.md.

Conventions: heartbeat 15 s, expiry 45 s, sweep every 5 s; writer = earliest `since` then id;
writes at most 2 s after a change; join retry 3 s; 256 participants per vault; relay body 1 MiB;
NOTIFY parts of 7000 bytes, reassembled within 30 s, 64 waiting; participant ids of 16 to 64
`[A-Za-z0-9_-]` (the app makes 22); six cursor colours by participant.

Assumptions (marked in the spec, reported to the workflow, not settled):
- The desktop app takes no part in sessions or presence: app/src-tauri (its shell's live stream
  and relay) is outside this task's paths.
- §Q16 (a)'s co-authors on a session's writes and the Changes feed's undo of a session as a
  whole are not built: history has no co-author field and the push carries one actor; the
  writer is recorded alone (as §Q16 (b)).
- Sharing presence is on by default, per browser.
- The same note in two panes of one page starts no session (the panes already share one
  document); only the active pane's note is the page's presence.
- The writer's write interval of 2 s.
- y-codemirror.next's licence "(verify)": verified MIT from the package metadata and its
  LICENSE file; `make app-licences` passes.
