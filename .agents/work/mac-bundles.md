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

Owner 2026-12-11: `make bundles` failed on the Mac. Fixed (uncommitted; decision
2026-12-11-make-bundles-builds-and-checks-the-macos-app-and-dmg-on-a-ma): app,dmg on Darwin,
Apple's xattr first (scripts/apple-tools.sh), CI=true skips the Finder dmg layout,
scripts/bundle-smoke-macos.sh; `make bundles` + `make bundle-smoke` pass here (arm64).
Then the owner's answers, built: no licence prompt on the dmg or the msi (tauri.{macos,windows}
.conf.json, LICENSE installed instead; decision 2026-12-11-the-macos-dmg-asks-no-licence-…); Intel
Macs dropped (release.yml aarch64-apple-darwin, sidecar lipo + about.toml x86_64-apple-darwin
removed, docs; decision 2026-12-11-intel-macs-are-no-longer-supported-…). Also setup.test.sh: no
`make --eval` (macOS make 3.81; Makefile `print-%`); vault-cli tests r_3_3_61_* build the
expected path via `as_cwd` (macOS /var -> /private/var). Owner 2026-12-11: iCloud notice reworded
(recommended wording, all 12 locales, title + foreign text too, help page, SPEC R-3.6.141;
decision 2026-12-11-the-sync-notice-says-allmend-works-with-icloud-drive-onedriv). Next: `make check` green → rebuild + smoke
→ commit on this branch (owner pushes). Windows msi without licence page: confirmed only by CI.

## In progress

- nothing

## Goal of this branch

<!-- The roadmap item(s) from STATUS.md this branch delivers, with the proposal and the user's words. -->

## State

- **Done on this branch:** macOS bundle build and smoke (see continuation point).
- **Uncommitted:** nothing.
- **Open questions (this branch only):**

## Assumptions to confirm

<!-- Each assumption built on this branch where nothing written settled the question: its item in
docs/assumptions/ (`discipline assumptions add`) and where the spec marks it "(assumed <date>, not
confirmed; docs/assumptions/<proposal>.md#aN)". Removed when it is settled. -->
