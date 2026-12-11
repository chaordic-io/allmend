---
branch: mac-bundles
started: 2026-12-11
who: product owner, with Claude Code (macOS machine)
roadmap: "Build and test the macOS bundle locally (make bundles / make bundle-smoke on a Mac); starts-everywhere, R-3.6.137/138"
owns: [Makefile, scripts/bundle-smoke-macos.sh, scripts/bundle-smoke-macos.test.sh, .github/workflows/release.yml]
---

# Work on `mac-bundles`

<!-- This branch's continuation point and state. The shared roadmap and open questions are in
.agents/STATUS.md; `discipline work --list` shows every branch's front matter (who, roadmap, owns).
Update the continuation point after every step. When the
branch is merged: move what was done to HISTORY.md, anything still open to STATUS.md, then delete
this file. Budget: 80 lines. -->

## Continuation point (start here)

Committed f35eaca (2026-12-11, owner's name, no trailer; make check green on this Mac at 18:04,
make bundles + make bundle-smoke pass): the Mac bundle built and checked on a Mac (decision
2026-12-11-make-bundles-builds-and-checks-the-macos-app-and-dmg-on-a-ma); no licence prompt on the
dmg or msi, LICENSE installed instead; Intel Macs dropped; the sync notice reworded (12 locales);
fixed Connect's Undo through a linked folder (connect/engine.rs `real_place`) and macOS EINVAL on a
lock record (lease `folder_gone`); the gate runs on macOS (tests/tooling; menu rebuilt only where
installed, tests/menu.rs harness = false; notices notFound without a resource folder; formula parse
budget 18 ms on macOS); serde 1.0.230. Five decisions dated 2026-12-11.
Owner: "pull and merge with main, then push": origin/main (5c1f1eb, same serde bump) merged into
mac-bundles with no conflicts; make check green on the merge (18:25); merged and pushed to main.
Next: release.yml dry run (workflow_dispatch), then the publish job (draft release on a v* tag).
Open: the Windows msi without a licence page is confirmed only by a person running it.

## In progress

- nothing

## Goal of this branch

<!-- The roadmap item(s) from STATUS.md this branch delivers, with the proposal and the user's words. -->

## State

- **Done on this branch:** see the continuation point (f35eaca).
- **Uncommitted:** nothing.
- **Open questions (this branch only):**

## Assumptions to confirm

<!-- Each assumption built on this branch where nothing written settled the question: its item in
docs/assumptions/ (`discipline assumptions add`) and where the spec marks it "(assumed <date>, not
confirmed; docs/assumptions/<proposal>.md#aN)". Removed when it is settled. -->
