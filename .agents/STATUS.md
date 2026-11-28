# Status (last updated 2026-11-27)

<!-- A snapshot, rewritten in place. Budget: 150 lines (`discipline handover`). -->

## Roadmap (in the user's order)

The phases in docs/SPEC.md section 7, as discussed with the product owner on 2026-11-25:

0. **Set up** (discipline bootstrap): done. Decision:
   docs/decisions/2026-11-25-working-method-set-up-with-discipline-0-5-0.md.
1. **Local core:** built (vault-core, `mimirbase` CLI, stdio MCP, desktop app). The product is named
   **Mimirbase** (docs/decisions/2026-11-27-the-product-is-named-mimirbase.md).
2. **Sync server:** built (`mimirbased`, S3-compatible store only, SQLite/Postgres accounts, remote MCP,
   web client). The apps don't sync with the server yet: "app sync" comes after the MVP.
   MVP (local app) committed by the product owner as 62f80ec; MVP+ round (UX feedback, UTC times,
   rename, editor round) in progress on main.
3. **Mobile:** iOS and Android shells, capture, widgets, notifications. iOS needs macOS.
4. **Sharing:** members, roles, `@assign`, Today across vaults, SaaS deployment (server side mostly built).
5. **Later:** direct client-to-store sync, live co-editing, comments, ICS feed, E2EE, web clipper,
   calendar view and sync. Accepted and queued: version history (docs/proposals/version-history.md),
   LikeC4 diagrams. Before app sync: insights (link graph, note health, stats; proposals/insights.md).
   After app sync: notifications (desktop, web, mobile; no email; proposals/notifications.md).
   Last, after app sync and the sync server work: approvals (human-in-the-loop gates for agents,
   server-enforced, verifiable by other systems; proposals/approvals.md). Backlog proposals: calendar.md, web-clipper.md, business-model.md.

## Branches in flight

Not kept here: each branch's work file says who works on it, its roadmap item and what it owns, and
`discipline work --list` gathers them from git.

## State of the default branch

- **Built and verified:** phases 1–2 and the MVP+ work on main; gate `make check`, both e2e suites and
  `make smoke` green after each round; review loop current (173 unit-lens pairs).
- **Review:** `discipline review status` / `open` / `questions`.

## Open questions for the user

The product owner answers all of these; the branch's work file lists the current ones (and the
points gathered for the next report). `discipline assumptions` lists the spec markers.

## Follow-ups and known issues

- Mobile file access (phase 3):
  - Android: a user-picked folder is a content URI, not a filesystem path, so it needs an `Fs` adapter over Tauri's Android storage plugin.
  - Phones need change detection by rescan (on foreground and on a timer), since `notify` is desktop-only.
  - iOS builds need macOS and Xcode, so they run in CI only.
- Merge limits (no text lost, but untidy): a task without an id whose title and heading both change can appear twice; a description edit on one side plus a move on the other duplicates the task line.
- The sync HTTP transport (feature `http`, rustls with aws-lc-rs) doesn't cross-compile without a C toolchain. Verify it in the mobile CI builds (NDK, Xcode), or switch to the `ring` provider.
- Web bundle: adding binaryen (`wasm-opt`) to mise.toml could take the .wasm from 860 KB toward about 690 KB gzipped.
- Conflict cards (R-3.6.24): the core doesn't list conflict callouts or resolve them yet
  (`Session::conflicts`, `Op::ResolveConflict`); the desktop and web bridges return none, and the
  e2e journey is marked `needsCoreApi` (app/src/test/e2e/vault.e2e.ts:73). The callouts themselves
  are written, so no edit is lost.
- App sync, when built: its e2e and smoke suites include an agent on the server (remote MCP, an
  agent token) completing a task the app then shows, and reading a decision a person answered in
  the app (product owner, 2026-11-28, on headless agents).
- Windows and macOS builds come only from CI (release.yml: msi, app/dmg; check.yml builds all three
  OSes); no run has been seen to pass yet (`gh` not logged in here). All bundles are unsigned:
  signing certificates (Windows, Apple notarisation) are the product owner's call and a cost.
- Before the first release (open source, AGPL-3.0): a publishing pass: scan the git history for
  secrets and personal data, LICENSE and headers, licence checks allowing AGPL-compatible
  dependencies only, trademark notice, CLA or DCO, and a lawyer's review of the CLA and the
  open/proprietary line (decision 2026-11-28-client-and-sync-server-are-agpl-…).
- With sharing: a "Recently deleted" list of vaults (endpoint + UI) for restoring within 30 days.
- Flaky, root cause not yet found: app/src/shell/notes/NotesTree.test.tsx "moves a note dropped
  onto a folder" failed 1 in 30 isolated runs on 2026-11-28 after the settle() change, then 0 in
  260 isolated and 0 in 6 full runs; the failing output wasn't kept. Reproduce with a loop of
  `npx vitest run src/shell/notes/NotesTree.test.tsx` that keeps the first failing log.
- The web build's DirectoryStorage.read (crates/vault-wasm/js/src/storage.ts) does getFile() then
  arrayBuffer(): a file replaced at that moment by another program throws NotReadableError (seen in
  the e2e helper 2026-11-28, fixed there with a retry). Same retry + a test against the fake file
  system; queued with step 3a.
- Tauri mobile maturity is the main stack risk. Capacitor is the fallback (stack decision).

## How to resume

1. Read `.agents/README.md` and the files it lists.
2. Check out your branch; `discipline work` prints (or creates) its work file. Continue from its
   continuation point.
3. Run `mise install`, then the gate (`make check`) to confirm the tree is green, and check the review state.
