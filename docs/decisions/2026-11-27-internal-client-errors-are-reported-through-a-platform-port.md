---
title: Internal client errors are reported through a platform port
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, platform]         # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.35]
tests:
  - app/src-tauri/src/commands.rs r_3_6_35_internal_client_errors_are_logged_once_and_others_never
  - app/src/core/reporting.test.ts
  - app/src/platform/tauri.test.ts "R-3.6.35: reports an error into the shell's log…"
  - app/src/core/wasm.test.ts "R-3.6.35: passes a refresh failure no caller sees to the report"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question Q2, "E9: how should the UI report internal client errors when no server exists?":
CLAUDE.md says client errors are reported through our own endpoint, but the UI only turned
rejections into toasts and the web core swallowed its refresh failures, so real bugs in the field
went unseen. Answer by the product owner on 2026-11-27: "Take the recommendation": a small
`reportError` port on PlatformApi, the desktop log now, the server's client-error endpoint once
connected; expected codes are never reported.

## Decision

- `PlatformApi.reportError(error, operation)`. The runtime wraps the CoreApi so every call that
  rejects with `internal` is reported (then rejects as before); the web core passes its timer and
  focus refresh failures to the same report.
- Desktop: the `report_client_error` command logs it through `tracing` at error level, once, with
  the operation and the error text quoted (no forged log lines) and cut to 2,000 characters. The
  shell now logs through `tracing` (stderr, `VAULT_LOG` filter, default `warn`), like the CLI; its
  former `eprintln!` failure messages are error-level `tracing` events.
- Web: a no-op. vaultd has no client-error endpoint yet (checked 2026-11-27), so nothing is posted;
  wiring the post is part of connecting the web build to a server.
- Never reported: `notFound`, `conflict`, `invalid`, `io`, `unavailable`.

## Alternatives turned down

- Keep showing errors only: bugs stay invisible.
- Report nothing until vaultd exists, recorded as a decision: the desktop app has a log today.
