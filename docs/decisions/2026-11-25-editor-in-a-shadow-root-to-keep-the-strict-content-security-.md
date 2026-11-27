---
title: Editor in a shadow root to keep the strict content security policy
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [ux]
spec: ["3.6"]
tests: []
superseded-by:
---

## Trigger

Building the CodeMirror 6 editor (docs/proposals/local-core.md step 9). CodeMirror injects its base
styles as a `<style>` element, which the app's content security policy blocks, so in production
they would silently not load.

## Decision

- The editor runs inside a shadow root, where CodeMirror uses constructable stylesheets, which the
  CSP allows. Query-block widgets get their own React roots, and the global shortcut layer looks
  through the shadow boundary.
- CodeMirror 6.x is pinned under the one-week rule (state 6.7.6, view 6.43.15, commands 6.11.1,
  autocomplete 6.20.4). The editor is a lazily loaded chunk.
- The editor gets every structure it decorates from the core's spans (E12). Outside edits are merged
  into the editor state without moving the cursor (property-tested on UTF-16 boundaries).
- A demo page built with the production CSP, used for screenshots and visual checks, lives under
  `app/src/test/demo/` (test-only, `npm run build:demo`).

## Alternatives turned down

- **Relaxing the CSP with `'unsafe-inline'` styles:** weakens the defence against injected content
  from vault files.
- **Nonce-based styles:** CodeMirror can't take a nonce for the styles it creates at runtime.

## Conventions taken during the build

Checked in Chromium only so far. WebKitGTK and WKWebView are to be confirmed by the desktop
end-to-end suite.
