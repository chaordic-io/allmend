---
title: 'Live co-editing uses Yjs and y-codemirror.next, opt-in live events on the vault stream, and its own cursor drawing'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, app]            # one or two of the spec's areas, e.g. invoicing
spec: ["3.6 (R-3.6.176 to R-3.6.178)", "3.9 (R-3.9.15 to R-3.9.18)", "docs/spec/04-sync.md Live co-editing"]
tests: ["crates/allmend-server/src/live.rs", "crates/allmend-server/tests/db/cases/live.rs", "app/src/core/live.test.ts", "app/src/core/sse.test.ts", "app/src/shell/editor/liveText.test.ts", "app/src/shell/editor/liveSession.test.ts", "app/src/shell/editor/LiveHere.test.tsx", "app/src/test/e2e/coEditing.e2e.ts"]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/15
---

## Trigger

Task app-sync/15 builds docs/proposals/app-sync.md §3.15 (live co-editing when two people have a
note open), with the owner's answers §Q14 (a) (its own step after the others; this said (b)
until the wrap-up, 2026-12-23, decision 2026-12-23-app-sync-live-co-editing-as-its-own-step-…),
§Q15 (a) and §Q16 (a). The proposal names Yjs and
y-codemirror.next and leaves how presence rides the event stream, how cursors are drawn and how
the outside-edit bridge works to the build.

## Decision

- **Dependencies:** `yjs` 13.6.33 and `y-codemirror.next` 0.3.6 in the app (both MIT, checked by
  `make app-licences`; `npm audit --omit=dev` clean), pinned exactly. The binding's `yCollab` is
  used with no awareness object, and its `yUndoManagerKeymap` with a `Y.UndoManager` per editor,
  so each person's Ctrl+Z undoes only their own typing.
- **Live events are opt in on the existing event stream:** `GET /vaults/{id}/events?live=<participant>`
  adds `presence` and `relay` events to the stream; a stream without `live` is as before.
  Presence is said with `POST /vaults/{id}/presence` (heartbeat 15 s, expiry 45 s), messages with
  `POST /vaults/{id}/relay`; the server keeps presence in memory only and relays between replicas
  through `LISTEN/NOTIFY` on its own channel (`allmend_live`), cutting messages larger than one
  notification into parts.
- **Messages are our own small framing** (a type byte, then the payload): the Yjs sync steps 1
  and 2 and updates, a cursor as two Yjs relative positions, and the writer's "written" word (the
  file hash and the state vector its write held), which lets a follower tell at the end whether
  its typing is already in the file.
- **Cursors are drawn by the app** (a CodeMirror state field with class-based colours and a name
  widget), not by y-codemirror.next's remote selections plugin.
- **The bridge** maps an outside change through the CodeMirror `ChangeSet` of what the session
  changed since the writer's last write, and applies it into the Yjs text; a line diff (Myers,
  with a whole-text fallback past 2000 lines) turns two texts into that change set.
- **One participant per page per vault:** the note in the active pane, with a random id per page.

## Alternatives turned down

- **Live events on every event stream, unconditionally:** turned down because shipped clients
  (vault-core's `parse_event`, the wasm EventParser) read any unknown event as `resync`, so every
  presence change would make every desktop and CLI client resync.
- **A separate WebSocket or SSE endpoint for live co-editing:** turned down: a second long-lived
  connection per vault, with its own access re-check and replica relay, duplicates what the
  event stream already does (R-3.9.7).
- **y-websocket / a Yjs server (Hocuspocus):** turned down: a second server with its own state,
  which would hold the CRDT on the server and make it something other than temporary.
- **y-protocols' awareness and y-codemirror.next's remote selections:** turned down because those
  selections are styled with inline `style` attributes, which the web app's content security
  policy (`style-src 'self'`) blocks; the awareness protocol also adds a dependency for what one
  JSON message does. y-protocols was tried and removed again in this change.
- **A session per pane rather than per page:** turned down: two panes of the same note already
  share one document (R-3.6.109); a second participant from one page would relay to itself.

## Conventions taken during the build

- The writer is the participant with the earliest `since` (server ms), then the participant id.
- The writer writes at most 2 s after a change; a follower retries joining every 3 s.
- At most 256 participants per vault; a relay body at most 1 MiB; reassembly waits 30 s for the
  parts of one message and keeps at most 64 messages waiting.
