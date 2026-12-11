---
title: The macOS dmg asks no licence agreement; the app carries the LICENSE (and the Windows installer likewise)
date: 2026-12-11
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [desktop]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.138, R-3.6.145]  # the docs/SPEC.md section(s)
tests: [app/scripts/notices.test.ts, scripts/bundle-smoke-macos.sh, .github/workflows/release.yml]
superseded-by:               # set later: the file of the decision that replaced it
from:
---

## Trigger

Building the dmg on a Mac (decision 2026-12-11-make-bundles-builds-and-checks-the-macos-app-and-dmg-on-a-ma)
showed that it opens with the AGPL text as a licence agreement to accept: Tauri shows
`bundle.licenseFile` that way (set by decision 2026-12-02-the-agpl-is-applied-through-spdx-lines-…, so
the LICENSE travels in the bundles). The agent asked whether it was wanted, since the AGPL does not
require accepting it to use the app. The product owner: "no license prompt necessary." Asked
whether that included the Windows installer's licence page: "Windows instaler should also not show
license."

## Decision

- The macOS dmg opens with no licence agreement: `app/src-tauri/tauri.macos.conf.json`, which Tauri
  merges over `tauri.conf.json` on a Mac, sets `bundle.licenseFile` to null.
- So the AGPL text still travels with the Mac download (the 2026-12-02 decision; the notices file
  points to "the LICENSE file"), the same config puts `LICENSE` in the app as a resource
  (`Allmend.app/Contents/Resources/LICENSE`).
- The Windows msi likewise: `app/src-tauri/tauri.windows.conf.json` removes `licenseFile` (Tauri's
  WiX installer shows it as a licence page) and installs the LICENSE in the install folder;
  release.yml fails unless the installed LICENSE is the AGPL text. Whether the msi still shows a
  licence page is confirmed only by a Windows build (none here; release.yml installs silently).
- `tauri.conf.json` keeps `licenseFile` for the deb, rpm and AppImage, which ask nothing (`make
  licence-check` requires it).
- The Mac smoke (scripts/bundle-smoke-macos.sh) fails when the app lacks the LICENSE or the dmg asks
  for an answer (it mounts with nothing on stdin); notices.test.ts pins the config.

## Alternatives turned down

- Removing `licenseFile` from `tauri.conf.json` for every bundle: the Linux bundles carry the file
  without asking anything, and `make licence-check` requires it.
- Dropping the prompt without putting the LICENSE in the app: the Mac download would then carry no
  AGPL text at all, against the 2026-12-02 decision.
