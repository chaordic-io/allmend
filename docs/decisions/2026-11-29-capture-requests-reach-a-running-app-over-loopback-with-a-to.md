---
title: Capture requests reach a running app over loopback with a token
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, desktop]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.73]             # the docs/SPEC.md section(s)
tests: [app/src-tauri/src/instance.rs, app/src-tauri/tests/bridge.rs, crates/vault-cli/src/gui.rs, crates/vault-cli/tests/cli.rs, app/src/platform/tauri.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

`allmend add --gui` (decision 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va)
must open quick capture in the desktop app whether it is running or not. The app had no
single-instance handling: a second launch was a second app.

## Decision

- `allmend add --gui` starts the app's program with `--capture` (found by `ALLMEND_APP`, beside
  the CLI, or by the path the app records beside its per-user CLI copy), detached.
- Before it builds anything, an app started with `--capture` reads `instance.json` in its config
  folder (Tauri's `app_config_dir`, resolved with `dirs` as Tauri does) and sends `<token>
  capture` to the loopback port it names. On `ok` it exits; otherwise it starts and marks a
  capture pending, which the UI takes once (`take_capture_request`) as soon as it listens for the
  hotkey's event.
- Every app listens on `127.0.0.1:0`, writes the port and a random 128-bit token to
  `instance.json` (0600 on Unix, atomically), and answers only requests with the token.
- Only `--capture` launches hand over; other second launches (opening a folder) behave as before.

## Alternatives turned down

- `tauri-plugin-single-instance`: on Linux it goes through D-Bus (zbus and an async runtime),
  the dependency weight the shell already turned down for the opener (Cargo.toml's `open`
  comment).
- A Unix socket or named pipe: two implementations (std has no named pipes), where loopback TCP is
  one in std on every desktop OS.
- A file in the temp folder: shared between users on Linux; the user's config folder is not.
- Checking for a running app inside Tauri's `setup`: the main window is already created there,
  so a handing-over process could flash a window.
- A standalone capture window started by the CLI: a second copy of the capture UI and the core
  outside the app; the spec says the hotkey's fallback (06 "Desktop specifics").

## Conventions taken during the build

- The pending capture is taken only by a listener still active, so React's remount in development
  doesn't lose it.
- A stale `instance.json` (the app quit) is no error: nothing answers, and the new process starts
  the app, which writes a fresh one.
- An app writes `instance.json` only when the endpoint already there doesn't answer `<token>
  ping` (checked off the main thread before it binds): a second app (launched again, or with a
  folder) leaves the first reachable instead of naming a port that is gone once it quits
  (review finding app-shell#4).
- Each connection is answered on a thread of its own, its request line read within 2 s in all,
  so a local process that connects and stalls holds up no capture (app-shell#3). A capture is
  dispatched before `ok` is written.
- A request that comes while the UI is still loading is kept pending, as `--capture` is, and
  taken with it; once the UI has taken its first request, requests go to the hotkey's event
  (app-shell#5).
