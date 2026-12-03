---
title: 'The start-failure test answers the native box with a real key press through x11rb''s XTEST'
date: 2026-12-03
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [infra, ux]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.139]            # the docs/SPEC.md section(s)
tests: [app/src-tauri/tests/start_failure.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding app-shell#1: nothing tested that answering the "couldn't start" box ends the app with
exit code 1 (R-3.6.139); the integration test killed the app while the box was up.

## Decision

`tests/start_failure.rs` answers the real GTK box on its Xvfb: it gives the only mapped window the
keyboard focus and presses Escape through the XTEST extension, then asserts exit code 1 within 20
seconds and one error line. The X client is x11rb, a Linux-only dev-dependency with its `xtest`
feature; x11rb is already in the build through global-hotkey, so no crate is added.

## Alternatives turned down

- A debug-only answer read from an environment variable (like `ALLMEND_DEBUG_FAIL_START`): the
  box would not be shown on that run, so the path a person takes (show, answer, exit) is not the
  one tested, and the shell gains another debug switch.
- `xdotool key`: a program the gate's machines don't have (CI installs only libxdo), and finding the
  box's window still needs an X client.
