---
title: macOS builds are signed ad hoc and Windows stays unsigned for now; Linux releases support Ubuntu 22.04 and Debian 12 or newer
date: 2026-12-03
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [infra, ux]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.137, R-3.6.140]
tests: [app/scripts/startsEverywhere.test.ts, scripts/bundle-smoke.test.sh]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-03: "…for an already bundled app, how do we ensure that we either bundle
everything needed, or somehow, make it one click or as close as possible, for users to get what
they need? An app that won't start (even bypassing Apple security), is going to frustrate people."
docs/proposals/starts-everywhere.md answered it and asked four questions (§Q). The owner: "Agree
with your suggestions" on §Q3 and §Q4, then "Lets do as you recommend. Ad-hoc signing without Apple
Developer Program or Microsoft Trusted Signing for now."

## Decision

- **macOS (§Q1 (c)):** every build is signed ad hoc now (free; macOS then offers "Open Anyway" in
  Privacy & Security instead of calling the download damaged). A Developer ID with notarization
  (Apple Developer Program, USD 99 a year) comes before a public announcement, as build step 6.
- **Windows (§Q2 (c)):** the installer stays unsigned for the first release; the help page explains
  SmartScreen's "More info → Run anyway". Signing (Trusted Signing or an OV certificate) is build
  step 6, later.
- **Linux (§Q3 (a)):** the oldest supported systems are Ubuntu 22.04 and Debian 12; releases are
  built on Ubuntu 22.04.
- **Arch and others (§Q4 (a)):** the AppImage for the first release; an AUR package after it.

This replaces the unsigned-builds part of
docs/decisions/2026-11-25-proprietary-for-now-unsigned-builds-in-phase-1.md for macOS; Windows and
Linux stay unsigned as that decision said.

## Alternatives turned down

- Joining the Apple Developer Program and notarizing now (§Q1 (a), the recommendation for a public
  announcement): a yearly cost the owner defers; ad hoc first.
- Microsoft Trusted Signing or an OV certificate now (§Q2 (a), (b)): a cost deferred with Apple's.
- Only current Linux releases, built on Ubuntu 24.04 (§Q3 (b)): an AppImage built there does not
  run on Ubuntu 22.04 or Debian 12 (glibc 2.39 against 2.35 and 2.36).
- Ubuntu 20.04 (§Q3 (c)): more build work for an old base.
- An AUR package or Flathub in the first release (§Q4 (b), (c)): later.

## Conventions taken during the build

- The help page is a page in the repository (docs/help/if-allmend-doesnt-start.md), in English,
  since it must be readable when the app is not (assumed 2026-12-03, confirmed by the owner 2026-12-08).
