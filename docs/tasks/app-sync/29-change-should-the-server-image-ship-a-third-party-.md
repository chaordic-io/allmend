---
title: 'Change: Should the server image ship a third-party notices file for the web app''s npm packages (and the server''s crates)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [deploy, app/scripts/notices.ts, app/scripts/notices.test.ts, about.toml, Makefile, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a64' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T12:18:58.567Z'
base: ed564e4f0c4b4170466abdffbf1148bf315c2ab6
built: '2026-12-25T12:40:29.851Z'
built-tree: fb76d0a7f0e4817e3e7d0d26bc2ed9a2a69ee389
units: [dependencies, infra]
blocked-by:
---

## Brief

Should the server image ship a third-party notices file for the web app's npm packages (and the server's crates)? Answer: Generate THIRD-PARTY-NOTICES.txt in the image build with cargo-about and app/scripts/notices.ts, as the desktop bundles do (R-3.6.145) (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a64). Where: — built (task app-sync/08 · deploy/allmend-server/Dockerfile (web stage and the runtime COPY)). The image now distributes the npm code bundled into app/dist. The desktop bundles carry notices; the server image never has. This is a licensing question, so it is for the owner.

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- `app/scripts/notices.ts --for image` lists the server (`allmend-server`) for Linux x86-64 and
  ARM64 and the WebAssembly modules for wasm32, over the same npm lockfiles; the Dockerfile's
  `notices` stage writes it and the runtime copies it to `/usr/share/doc/allmend-server/`
  (decision 2026-12-25-the-server-image-writes-its-third-party-notices-in-a-stage-o).
- Tests: `app/scripts/notices.test.ts` (the image's programs, targets, cargo-about pin and copy
  pinned to the Dockerfile, Makefile and smoke), `deploy/smoke.test.sh` (a missing or incomplete
  file fails the smoke), `make notices-check` (the image's check in the gate), `make smoke`.
- Assumed: the image's platforms are Linux x86-64 and ARM64 (those of its distroless base); the
  smoke looks for tokio and react as markers of the server's crates and the web app's packages.
