---
title: The desktop app updates itself from GitHub releases after asking; a Settings tick box turns the check off; 0.1.1
date: 2026-12-11
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, release]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.168]           # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/auto-update.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-11: "can we do an auto-updater feature, using Tauri, that checks Githubs
releases for new versions and updates in place after prompting for update, where possible (appimage
and Mac I think?)". After the agent's feedback (which packages can update, the update key, the
check contacting GitHub, 0.1.0's timing): "Make auto-update also an tickbox they can disable in
settings. I think we do it as a release 0.1.1".

## Decision

- The desktop app checks GitHub's latest published release (`latest.json`) 10 s after start and
  every 24 hours, and on "Check now" in Settings → Updates. A tick box there, "Check for updates
  automatically", on by default and kept per device, turns the automatic check off; then the app
  never contacts GitHub on its own.
- A newer version is offered with its notes: Install and restart / Later / Skip this version. The
  AppImage, the macOS app and the Windows msi update in place; the deb and rpm get the release page.
- Updates carry Tauri updater signatures from the owner's update key; anything else, or an older
  version, is refused. Every open editor is saved and every vault stopped before the restart; an
  edit that can't be saved stops the update.
- Drafts and pre-releases are never offered. It ships in 0.1.1; 0.1.0 goes out without it.
- Details: docs/proposals/auto-update.md; SPEC R-3.6.168.

## Alternatives turned down

- Checking only on request: the owner chose automatic checks with a tick box to turn them off.
- Shipping it in 0.1.0 by holding the draft: the owner chose 0.1.1; 0.1.0 users update by hand once.
- Installing deb/rpm through the plugin's pkexec/sudo: an admin prompt from the app, and a terminal
  `sudo` fallback with no terminal; the release page instead, until an apt/dnf repository exists.
- The updater in the webview (JS plugin): it would need updater and process permissions in the
  webview; the shell keeps such powers in Rust, as it does the folder picker.
- A beta channel: not now; stable published releases only.
