---
title: 0.2.0 is app sync and the web app; mobile is 0.3.0
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [method]               # one or two of the spec's areas, e.g. invoicing
spec: [docs/SPEC.md section 7]
tests: []
superseded-by:               # set later: the file of the decision that replaced it
from: 
---

## Trigger

After app sync was built and verified, the owner asked on 2026-12-26: "Our changes now, I think
they are v0.2.0 worthy, right?" Told that the release plan
(docs/decisions/2026-12-03-release-plan-0-1-0-is-desktop-with-safe-bring-your-own-sync-.md) made
0.2.0 one batch of the Android, iOS and iPadOS apps with app sync, the owner decided: "Mobile is
0.3.0".

## Decision

- **0.2.0** is app sync (docs/proposals/app-sync.md) with the sync server, the web app (installable,
  offline, with the phone layout) and self-hosting, on top of the 0.1.x desktop app. It is released
  without the mobile apps.
- **0.3.0** is the Android app and the iOS and iPadOS app.
- This replaces the 0.2.0 part of the 2026-12-03 release plan; its 0.1.0 part stands. The release
  itself (push, notes, tag) is the owner's.

## Alternatives turned down

- Keep the plan: hold app sync back until the mobile apps ship with it as one 0.2.0. Turned down:
  the web app already gives phones sync, installed to the home screen and offline, and the native
  apps are a large, risky piece of work (Tauri mobile is the stack's main risk; iOS needs macOS).
