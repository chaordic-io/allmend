---
title: make bundles builds and checks the macOS app and dmg on a Mac
date: 2026-12-11
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [desktop]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.137, R-3.6.138]  # the docs/SPEC.md section(s)
tests: [scripts/bundle-smoke-macos.test.sh, app/scripts/startsEverywhere.test.ts, app/scripts/notices.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/starts-everywhere.md
---

## Trigger

The product owner, on a new Mac (2026-12-11): "make bundles failed to build on this machine (a mac).
It has passed in the past on Linux machines. I am mostly concerned with building and testing a mac
bundle." `make bundles` asked Tauri for `deb,rpm,appimage` on every OS ("invalid value 'deb' for
'--bundles' [possible values: ios, app, dmg]"); the macOS checks lived only inline in release.yml.

## Decision

- `make bundles` builds the formats of the OS it runs on: `deb,rpm,appimage` on Linux, `app,dmg` on
  macOS. `BUNDLE_TARGET` builds for another triple (`aarch64-apple-darwin`, as release.yml; Apple
  silicon only since decision 2026-12-11-intel-macs-are-no-longer-supported-…); by default the
  host's.
- `make bundle-smoke` on a Mac runs scripts/bundle-smoke-macos.sh: the third-party notices in the
  app, a valid ad-hoc signature, arm64 in every program, and the app copied out
  of the dmg started with a fresh home on an empty folder. release.yml's
  macOS job runs the same `make bundle-smoke` instead of its own inline copy (one implementation).
- On macOS the bundler runs with Apple's own `xattr` first on its PATH (scripts/apple-tools.sh links
  /usr/bin/xattr into target/tools/apple): Tauri runs `xattr -cr` on the app, and a Python
  environment with the `xattr` package (here the owner's global mise Python) puts an `xattr`
  without `-r` earlier on PATH ("failed to run xattr: option -r not recognized"). The build does
  not rely on the machine's PATH (owner 2026-12-03, decision
  2026-12-03-the-build-installs-its-own-prerequisites-…).
- On macOS the bundler runs with `CI=true`, which makes Tauri pass `--skip-jenkins` to its dmg
  script and skip the Finder AppleScript that lays out the dmg window. A terminal without
  Automation permission for Finder fails that script ("Can't set statusbar visible of container
  window"), and release dmgs are built on GitHub, where CI is set, so they never had the layout:
  the local dmg is now the one release.yml builds.
- The dmg asks no licence agreement (decision
  2026-12-11-the-macos-dmg-asks-no-licence-agreement-the-app-carries-the-); the smoke mounts it
  with nothing on stdin, so an agreement would cancel the mount and fail it. It copies the app
  under target/, not the system's temporary folder, where WebKit
  logs "sandbox_extension_issue_file_to_process failed … Operation not permitted" for an app
  inside /var/folders/…/T and never does for an installed one.

## Alternatives turned down

- Uninstalling the Python `xattr` package or reordering the owner's PATH: fixes one machine, and the
  build must not depend on the machine's state (2026-12-03).
- Putting /usr/bin first on the whole Makefile's PATH: shadows mise's tools (python3 and others)
  for every target.
- Granting the terminal Automation permission for Finder to get the styled dmg window: a manual,
  per-machine step, and the dmg would differ from the release's; `TAURI_BUNDLER_DMG_IGNORE_CI`
  turns the layout back on if the release ever wants it.
- Keeping the macOS checks inline in release.yml and a second copy for local runs: two copies of
  the same check drift (the inline mount already lacked the licence answer, so it would have failed
  on the first release run).

## Tried and abandoned

- Answering the dmg's licence agreement in the smoke (`yes | hdiutil attach`; with `-quiet` hdiutil
  cancels it whatever stdin says): worked, then the product owner dropped the agreement itself.
