---
branch: release-publish
started: 2026-12-11
who: product owner, with Claude Code (macOS machine)
roadmap: "The first release: release.yml proven by a dry run, and a version tag drafts a GitHub Release with the downloads"
owns: [.github/workflows/release.yml, mise.lock, docs/release-notes]
---

# Work on `release-publish`

<!-- This branch's continuation point and state. The shared roadmap and open questions are in
.agents/STATUS.md; `discipline work --list` shows every branch's front matter (who, roadmap, owns).
Update the continuation point after every step. When the
branch is merged: move what was done to HISTORY.md, anything still open to STATUS.md, then delete
this file. Budget: 80 lines. -->

## Continuation point (start here)

Owner 2026-12-11: "can we ... when we tag a version, automatically also publish a release, with the
downloads attached per platform?"; then "proceed as you see fit ... self-sign for now ... release
0.1.0 without [a Developer ID]". release.yml had never run. Dry run (workflow_dispatch on main
0ff48b1, run 48836150444): cli-static aarch64 failed at mise (mise.lock had no linux-arm64 entries;
added with `mise lock --platform linux-arm64`). Built (uncommitted): the `publish` job (v* tag only,
after desktop + cli-static, draft release, SHA256SUMS, tag = app version, notes from
docs/release-notes/<v>.md with absolute links; decision 2026-12-11-a-version-tag-drafts-a-github-
release-with-every-download), its test in app/scripts/startsEverywhere.test.ts, SPEC R-3.6.138,
release notes. make check green (2026-12-11), committed on release-publish. Dry run so far: macOS
dmg job, x86 CLI and server image passed. Next: Windows + Linux jobs of run 48836150444 → merge to
main, push → dispatch release.yml again (must be all green) → owner tags v0.1.0 → review → publish.

## In progress

- nothing

## Goal of this branch

<!-- The roadmap item(s) from STATUS.md this branch delivers, with the proposal and the user's words. -->

## State

- **Done on this branch:**
- **Uncommitted:**
- **Open questions (this branch only):**

## Assumptions to confirm

<!-- Each assumption built on this branch where nothing written settled the question: its item in
docs/assumptions/ (`discipline assumptions add`) and where the spec marks it "(assumed <date>, not
confirmed; docs/assumptions/<proposal>.md#aN)". Removed when it is settled. -->
