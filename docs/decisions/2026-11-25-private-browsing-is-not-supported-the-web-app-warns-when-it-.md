---
title: Private browsing is not supported; the web app warns when it detects it
date: 2026-11-25
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [web, ux]              # one or two of the spec's areas, e.g. invoicing
spec: ["3.12"]               # the docs/SPEC.md section(s)
tests: [crates/vault-wasm/js/test/storage.test.ts, app/src/platform/tauri.test.ts, app/src/shell/Shell.test.tsx, app/src/test/e2e/shell.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

While wiring the web app to the WASM core, every web end-to-end journey failed in WebKit: a WebKit
context without a saved profile (what a private window is) refuses the origin private file system
(OPFS) with `UnknownError`, while a persistent profile works. Safari's private browsing most likely
behaves the same, so the web app could not keep a vault there. Asked what to do, the product owner
answered (2026-11-25): "Just warn in case private browsing, it is not supported."

## Decision

- Private browsing is not a supported way to run the web app.
- At start the web client checks that OPFS can keep a file (it creates, writes and removes a probe
  file). When it can't, the no-vault screen warns that private windows aren't supported and asks for
  a normal window, and it doesn't offer a vault in the browser's storage. A folder the user picks is
  still offered where the browser can (it is real disk, not the private window's storage).
- Detection is by capability, not by guessing the window type: only a browser that refuses OPFS is
  detected. In a private window where OPFS works (Chromium, Firefox), the app runs as usual and the
  storage is gone when the window closes; that case is not detected (see below).

## Alternatives turned down

- **Support private windows with an in-memory vault:** everything would be lost on close, which
  breaks "never lose an edit"; the product owner chose not to support private browsing.
- **Detecting private windows by heuristics (storage quota size, `persisted()`):** browser-specific
  and changes between versions; a wrong guess would block normal windows. Capability detection
  can't be wrong about whether storage works.

## Conventions taken during the build

- The probe folder is `vault-probe` at the OPFS root, removed right after the check.
- The warning replaces the "browser storage" body text on the no-vault screen and is an alert
  (`role="alert"`), so screen readers announce it.
