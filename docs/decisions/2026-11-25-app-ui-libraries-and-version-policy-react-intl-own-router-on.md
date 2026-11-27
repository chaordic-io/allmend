---
title: "App UI libraries and version policy: react-intl, own router, one-week npm cool-off"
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

App scaffold (docs/proposals/local-core.md step 8), built during "do phase 1 and phase 2 in full now"
(product owner, 2026-11-25).

## Decision

- **i18n: react-intl** (FormatJS) with ICU messages. The 12 catalogues live in `app/src/i18n/locales/`,
  with a completeness test and no ß in de-CH. Dates and plurals go through `Intl`.
- **Routing:** a small hand-written hash router (`app/src/shell/routing/`, round-trip property-tested)
  instead of a routing library, because the app has a handful of fixed sections (S2, E6).
- **Versions:** exact pins. A new npm release is taken only after it has been out for a week.
  TypeScript stays on 6.0 while typescript-eslint doesn't support 7.
- **`ignore-scripts=true`** for npm with no exceptions.
- **Core boundary:** `app/src/core/CoreApi` is the only way the UI reaches vault content, through
  Tauri commands on desktop and mobile and WASM on the web. The UI never parses markdown (E12).
  Until the Rust API settles, the shapes are kept in step by a shared JSON fixture. Generating the
  TypeScript types from Rust (ts-rs or specta) is a follow-up, for E2.
- **Quick-capture hotkey:** the global-shortcut plugin's Linux backend is X11-only, so under Wayland
  the hotkey isn't registered and the fallback in 06 applies.
- **Shell coverage:** the shell has its own coverage floor (65%, ratcheted from 67%) because
  `main`/`run`, the native dialog and hotkey registration need a display. The desktop end-to-end
  suite covers them.

## Alternatives turned down

- **react-i18next:** weaker ICU plural and select support across 12 locales.
- **react-router / TanStack Router:** more dependency than a few fixed routes need.
- **Taking the newest npm release immediately:** supply-chain risk from compromised fresh releases.
