---
title: Signal handlers before startup; tests take the port the server bound
date: 2026-12-07
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.16]             # the docs/SPEC.md section(s)
tests: [process::a_stop_while_starting_is_graceful, process::the_binary_migrates_serves_and_stops_gracefully, server::tests::a_taken_port_is_replaced_by_another]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

`process::the_binary_migrates_serves_and_stops_gracefully::sqlite` failed once (2026-12-07, a
full `cargo test -p allmend-server` under parallel load) with "graceful exit; logs:" and an empty
log. Two causes together, each reproduced on its own:

- The test bound port 0, released it and wrote that port into the child's config. A parallel case's
  in-process server took the port, answered `/healthz` (200) and `/nope` (404 with the trace id),
  and the test sent SIGTERM to a child still connecting its store and database. With a decoy
  server on the port the old test fails every time, killed by signal 15 with an empty log.
- `shutdown_signal()` installed its handlers only when first polled, which axum does in a task it
  spawns once serving starts. A SIGTERM during startup took the default action and killed the
  process without a log line. SIGTERM 20 ms after spawn failed every time.

## Decision

- `server::shutdown_signal()` is a plain function that installs the SIGTERM and SIGINT handlers
  (Windows: Ctrl-C) when called and returns the future; `allmend-server serve` calls it first, then
  logs `allmend-server starting`. A signal from then on stops the server gracefully, after it
  finishes starting (a migration is never cut off). R-3.8.16.
- Tests that start `allmend-server` as a child never trust a port they chose and released. The
  process cases leave `listen` on port 0 and read the port from the child's own `allmend-server
  listening` line (`addr`). test-support's `Server`, which needs the port in `public_url` before
  the start, already waited for its own log line; it now starts again on another port (up to 5
  times) when the port was taken, instead of failing the case.

## Alternatives turned down

- Keep the pre-chosen port and wait for the child's "listening" line before probing: still fails
  the case when another process takes the port first; port 0 removes the race.
- Cancel startup on a signal (select startup against the shutdown future): dropping a migration
  or a store probe in the middle is harder to reason about than letting startup finish.
- Block signals from exec until the handlers are installed: needs unsafe `sigprocmask` code for a
  window of a few milliseconds (config and telemetry), which the `starting` line marks instead.

## Conventions taken during the build

- Other "bind 0, release" uses checked: `vault-core` `sync/http.rs`'s stub keeps its listener;
  `app/src-tauri/src/instance.rs`'s stale-endpoint test only needs the port not to answer its
  protocol, which any other listener also fails to do.

## Amended 2026-12-07 (review question vaultd#1)

Startup can wait on retries for a minute (object_store's default RetryConfig against an
unreachable store; the database's acquire timeout), and with the handlers installed first,
Ctrl-C did nothing meanwhile. Now a second SIGTERM or SIGINT stops the process at once, at any
point, with one line (`a second stop signal: stopping at once`) and exit code 130; the first
still finishes startup, so a migration is never cut off by one signal. Turned down: every signal
waits for startup (an operator stuck for a minute); cancelling startup on the first signal before
migrations (two kinds of first signal to explain). Recommended answer under the owner's standing
instruction, assumed, not confirmed. Test: process::a_second_stop_while_starting_stops_at_once.
