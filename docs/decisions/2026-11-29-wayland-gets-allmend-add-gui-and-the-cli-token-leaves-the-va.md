---
title: Wayland gets allmend add --gui and the CLI token leaves the vault folder before the first release
date: 2026-11-29
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner (delegated)] # who decided (names or roles); empty when an agent decided alone
area: [ux, security]
spec: []
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Both were open questions blocking the path to the first release. The product owner, 2026-11-29:
"If decisions are needed that are blocking progress, take your recommendation, but keep going." Taken
by the main session on that standing instruction, as recommended, and reported to the product owner
at their next check-in.

## Decision

1. **Wayland quick capture:** build `allmend add --gui` (the capture window opened from the CLI, so
   a desktop shortcut can call it where global hotkeys don't work), as the spec (docs/spec/06-ux.md
   quick capture), app/src-tauri/src/quick_capture.rs and app/src/platform/api.ts already promise.
   Built in the agents-in-the-app step, which makes the desktop app ship the `allmend` CLI.
2. **The CLI's device token leaves the vault folder:** `allmend clone`/`login` no longer write it to
   `.allmend/local/credentials` (readable by any agent working in the vault); the token lives in the
   OS keychain, falling back to an owner-only file in the user's config folder, never in a vault
   (CLAUDE.md: tokens never in vault files). docs/proposals/app-sync.md Q12 (a). Built in the
   publishing pass, before the first release.

3. **The CLI on PATH from system packages** (raised while building agents-in-the-app step 1; taken on
   the same standing instruction): the `.deb` and `.rpm` install `allmend` as `/usr/bin/allmend`, as
   system packages are expected to, removed by the package manager; the AppImage, `.dmg` and `.msi`
   keep docs/proposals/agents-in-the-app.md §Q9 (a): on PATH only on request, with Undo (§Q9 was
   about the app changing the user's PATH itself). Clears the assumption marked at R-3.6.74.

## Alternatives turned down

- Wayland: drop the promise from the spec and comments (the cheaper option): Wayland is common on
  Linux, including the product owner's own Hyprland, and the hotkey is a headline feature.
- Token: keep writing it in the vault folder until app sync: an agent in the vault (the product's
  core use) could read a credential that grants the device's access.
