---
title: Each sync round is one trace through a round_starts hook on the transport
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.28]                     # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/http.rs, crates/vault-core/src/sync/tests/link.rs]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/04            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

App sync §3.12: each sync request sends a `traceparent` with a new trace id per round, so the server's logs of one round share it, and the shell logs the trace id with any failed round.

## Decision

`SyncTransport` and `AsyncTransport` gain `round_starts()` (default: nothing), which the client calls once per round, confirmed write and link, after taking its locks. `HttpTransport` then draws a new random 16-byte trace id (`getrandom`, never all zero) and sends `traceparent: 00-<trace>-<random span>-01` on every request until the next round; `trace_id()` gives it to the shell for its log line. The event stream opens under a fresh trace of its own. `HttpTransport::with_clients` takes the app's own TLS clients.

## Alternatives turned down

- A trace id per request: the server's logs of one round would not join.
- Passing a trace id through every transport method: changes every implementation and test double for a header only HTTP sends.
- Bringing in the `opentelemetry` crate to make the header: a dependency (and Cargo.lock change) for one formatted string.
