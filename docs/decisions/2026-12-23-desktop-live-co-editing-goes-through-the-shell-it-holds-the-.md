---
title: 'Desktop live co-editing goes through the shell: it holds the stream and posts, the page hears events'
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, app]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.176, R-3.9.15, R-3.9.16]  # the docs/SPEC.md section(s)
tests: [app/src-tauri/tests/live.rs, app/src-tauri/src/live.rs, app/src/platform/live.test.ts, app/src/core/live.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/23
---

## Trigger

Task app-sync/23 (proposal docs/proposals/app-sync.md §3.15): the desktop app did not join
presence or live sessions; only the web app did, as its page reaches the server that serves it with
its own cookie. On the desktop every server request runs in the shell, with the device's token from
the keychain and the certificate rules of R-3.4.33, and the page has neither.

## Decision

- `app/src/core/live.ts` keeps one hub (presence, heartbeat, relay queue, reconnects, names) and
  reaches the server through a `LiveLink`: the web app's link is its own `fetch` to the page's
  origin (`createLive`, unchanged for callers); the desktop's (`app/src/platform/live.ts`) is the
  shell. So the desktop runs exactly the web's session logic.
- The shell (`app/src-tauri/src/live.rs`) has five commands: `live_targets` (each open vault that
  syncs with a server this computer is signed in to, with a key of server, server vault and
  device), `live_open` (opens `GET /vaults/{id}/events?live=<participant>` with the device's
  token, returns once the server took it), `live_presence`, `live_relay` (through the open
  stream's sign-in; a boolean, never an error for a refusal) and `live_close`. What the stream
  hears (`presence`, `relay`, `resync`, and `closed` when it ends) goes to the page as
  `shell://live` events named by participant. The participant id is checked against R-3.9.15's
  alphabet before it reaches a URL.
- The page asks `live_targets` again on every `syncStatus` core event (sign-in, sign-out, link,
  disconnect all send one), and when a stream ends or can't be opened: closing a vault sends no
  `syncStatus`, so the shell closes the vault's streams (`closed`) and the page then finds the
  vault gone. A `live_open` refused because the server no longer takes the sign-in reconnects
  that server's vaults, as every other account command does (R-3.4.35).
- Each `live_open` gets a number when it is asked and answers it; the stream's events carry it and
  `live_close` names it. The page keeps one participant per vault across a change of target, so
  two opens of one participant can overlap: the one asked last stays (an older one answered later
  is closed at once), a replaced stream is told `closed`, and a late close of an older stream
  leaves the newer one open. Turned down: closing by participant only (a late close of an
  aborted open killed the stream that replaced it, silently) and chaining a participant's
  commands in the page (it would also have to order the shell's answers).
- One reader of server-sent events, vault-core's `SseReader` (the standard's rules, with a property
  test), for the sync runner and the shell; the shell's requests go through vault-core's `sent`,
  so a refusal reads as every other account call's. A second reader in the shell, as first built,
  had drifted from the runner's (trimming, joining data lines) and was folded into one.

## Alternatives turned down

- **Giving the page the device token and letting it fetch the server itself:** the token would sit
  in the web view's memory, and the page would bypass the certificate pinning of R-3.4.33.
- **A generic "fetch through the shell" command:** any path on the server with the device's token,
  from the page; more than the live side needs, and a wider door.
- **A Tauri `Channel` per stream instead of events:** it can't be driven from the shell's tests
  through the mock runtime, which have no page to receive it; events can be listened to in the
  test and are filtered by participant on the page.
- **A second copy of the hub for the desktop:** two implementations of the session's transport rules
  (reconnect, relay retry, the presence heartbeat) to keep in step.
- **Using vault-core's SSE reader:** it is private to the HTTP transport and keeps only `head` and
  `rev`; widening vault-core for this is outside the task.

## Conventions taken during the build

- A stream the page closes stops being read at once; the blocking HTTP read ends at the server's
  next keep-alive (15 s), when the server sees it closed. The page says "no note open" before it
  releases a note, so others see it leave at once.
- A vault that syncs with no server is refused with the existing `notConnected` code.
