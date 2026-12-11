---
title: Intel Macs are no longer supported; macOS releases are Apple silicon only
date: 2026-12-11
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [desktop]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.137, R-3.6.138]  # the docs/SPEC.md section(s)
tests: [app/scripts/startsEverywhere.test.ts, app/scripts/notices.test.ts, app/scripts/sidecar.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from:
---

## Trigger

Building the Mac bundle locally (decision 2026-12-11-make-bundles-builds-and-checks-the-macos-app-and-dmg-on-a-ma),
the agent noted that only the arm64 build was tested here, while release.yml built one universal
app (decision 2026-12-03-bundles-embed-the-webview2-bootstrapper-macos-is-one-univers). The product
owner: "Arm64 bundles are enough I think", then "I think we can drop intel macs entirely, as Apple
did the same recently. It's 6-7 years out of date now."

## Decision

- Supported Macs are Apple silicon only. Replaces the "one universal app (Apple silicon and Intel)"
  part of decision 2026-12-03-bundles-embed-…; the rest of that decision stands.
- release.yml builds the macOS app for `aarch64-apple-darwin` (explicitly, whatever the runner's
  architecture), and the Mac smoke (scripts/bundle-smoke-macos.sh) fails unless every program in the
  app is arm64.
- What only the universal build needed goes: the `lipo` join of the CLI (app/scripts/sidecar.ts),
  the `x86_64-apple-darwin` Rust target in release.yml and in cargo-about's platforms (about.toml).
- The help page (docs/help/if-allmend-doesnt-start.md), the 0.1.0 release notes and the spec say
  Apple silicon only.

## Alternatives turned down

- Keeping the universal app: a second architecture to build, ship (a larger download) and test, for
  Macs Apple itself no longer supports with new macOS releases; nothing on this project tests on
  Intel.
- A separate Intel download: the same cost, plus a choice for people to get wrong.
