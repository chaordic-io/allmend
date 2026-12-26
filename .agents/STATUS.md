# Status (last updated 2026-12-26)

<!-- A snapshot, rewritten in place. Budget: 150 lines (`discipline handover`). -->

## Roadmap (in the user's order)

The phases in docs/SPEC.md section 7, as discussed with the product owner on 2026-11-25:

0. **Set up** (discipline bootstrap): done. Decision:
   docs/decisions/2026-11-25-working-method-set-up-with-discipline-0-5-0.md.
1. **Local core:** built (vault-core, `allmend` CLI, stdio MCP, desktop app). The product is named
   **Allmend** (docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md).
2. **Sync server:** built (`allmend-server`, S3-compatible store only, SQLite/Postgres accounts, remote MCP,
   web client). **App sync** (docs/proposals/app-sync.md) and review-answers-2026-12-21 are built
   (2026-12-21 to 2026-12-23, through 81761bb): the desktop and web apps sign in, upload, open and
   link vaults and sync in the background; conflict cards; server-confirmed claims; the phone on the
   web (bottom bar, installable, offline); hosting (`GET /info`, invite links, well-known discovery,
   quotas, the Server page); stateless replicas; devices vouching for their agents and agents'
   own tokens (Connect, Settings → Agents, Connect by URL); live co-editing on web and desktop with
   co-authors and undo of a session. docs/assumptions/app-sync.md holds the owner's questions
   (A145 and the review's Connect/co-author assumptions matter most). Retro proposal:
   docs/proposals/retro-2026-12-23.md (status proposal, §Q1–3 for the owner).
   MVP (local app) committed by the product owner as 62f80ec; MVP+ round (UX feedback, UTC times,
   rename, editor round) in progress on main.
3. **Mobile (0.3.0):** iOS and Android shells, capture, widgets, notifications. iOS needs macOS.
   Releases (owner 2026-12-26, decision 2026-12-26-0-2-0-is-app-sync-and-the-web-app-mobile-is-0-3-0):
   **0.2.0** is app sync with the server, the web app and self-hosting (built and verified; the
   release is the owner's); **0.3.0** the Android, iOS and iPadOS apps.
4. **Sharing:** members, roles, `@assign`, Today across vaults, SaaS deployment (server side mostly built).
5. **Later:** direct client-to-store sync, live co-editing (built in the web app with app sync), comments, ICS feed, E2EE, web clipper,
   calendar view and sync. Accepted and queued, in this order (2026-11-29): the rename to Allmend
   (done), agents in the app (done 2026-11-30, test build 3c), friendlier linking (done 2026-11-30), a notes round (done 2026-12-01) (templates, daily-note button, note embeds, outline, bookmarks,
   math, tabs and split view; decision 2026-11-30-first-release-adds-templates-…), LikeC4 diagrams (dropped 2026-12-01: Mermaid C4 instead), version history (done 2026-12-01, test build 4), procedures (done 2026-12-01), a people-and-agents list (done 2026-12-01), PDF contents in search (owner 2026-12-01), visual table editing (owner 2026-12-01, pre-release), insights (done 2026-12-01); then the publishing
   pass and the first release; agent scorecards after insights. The queue with estimates: .agents/work/main.md (0.1.0, desktop: everything before app sync, plus starts-everywhere and bring-your-own sync made safe; 0.2.0 was to be Android, iOS and iPadOS with app sync as one batch, decision 2026-12-03-release-plan-…; since 2026-12-26 0.2.0 is app sync and the web app, mobile 0.3.0). Before app sync: insights (link graph, note health, stats; proposals/insights.md).
   After app sync: notifications (desktop, web, mobile; no email; proposals/notifications.md).
   Last, after app sync and the sync server work: approvals (human-in-the-loop gates for agents,
   server-enforced, verifiable by other systems; proposals/approvals.md). Backlog proposals: calendar.md, web-clipper.md; email-in.md (email in after app sync, email references earlier; owner 2026-12-02); agent-task-protocol.md (far
   down: only after real users have battle-tested the conventions and someone outside asks).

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
- `allmend watch` (CLI) starts a round only for changes it records as outside edits, so a CLI or
  MCP write by another process waits for the runner's next round, at most the 5-minute interval
  round (vault-cli/src/remote.rs, R-3.4.26); start one on every reported file instead (decision
  2026-11-30-the-watcher-reports-what-changed-on-disk).
- App sync, to check on real devices or in CI: a real-phone check of the phone layout before the
  release that ships it (decision 2026-12-23-app-sync-s-last-conventions-…; A111); A112 (service
  workers behind an untrusted certificate) and A113 (`tailscale serve`); the keychain on Windows
  and macOS only in CI.

- allmend-server's per-vault history GC inside `gc_once` (server.rs ~165) reads `jiff::Timestamp::now()`
  instead of the server's `Clock`, so tests can't freeze it (found 2026-11-29; no test depends on it yet).
- Mobile file access (phase 3):
  - Android: a user-picked folder is a content URI, not a filesystem path, so it needs an `Fs` adapter over Tauri's Android storage plugin.
  - Phones need change detection by rescan (on foreground and on a timer), since `notify` is desktop-only.
  - iOS builds need macOS and Xcode, so they run in CI only.
- Merge limits (no text lost, but untidy): a task without an id whose title and heading both change can appear twice; a description edit on one side plus a move on the other duplicates the task line.
- The sync HTTP transport (feature `http`, rustls with aws-lc-rs) doesn't cross-compile without a C toolchain. Verify it in the mobile CI builds (NDK, Xcode), or switch to the `ring` provider.
- Web bundle: adding binaryen (`wasm-opt`) to mise.toml could take the .wasm from 860 KB toward about 690 KB gzipped.
- Windows and macOS builds come only from CI (release.yml: msi, app/dmg; check.yml builds all three
  OSes); no run has been seen to pass yet (`gh` not logged in here). macOS is signed ad hoc (Apple
  silicon only since 2026-12-11, start-tested in release.yml); Windows is unsigned; Developer ID/notarisation and
  Windows signing wait (owner 2026-12-03, proposals/starts-everywhere.md step 6).
- Before the first release (open source, AGPL-3.0-or-later): the publishing pass is built
  (docs/proposals/publishing-pass.md: history scan, LICENSE/NOTICE/SPDX lines with `make
  licence-check`, AGPL-compatible allow list, TRADEMARKS.md, CONTRIBUTING.md, release notes, the
  CLI token out of the vault, 0.1.0 prepared). Left for the owner: its §Q (holder, trademark, the
  private review snapshots in `refs/review/trees/*` never pushed, third-party notices in the
  bundles, a licence line in the app), the CLA text and a lawyer's review of it (decision
  2026-11-28-client-and-sync-server-are-agpl-…).
- With sharing: a "Recently deleted" list of vaults (endpoint + UI) for restoring within 30 days.
- Files in the tree (step 3a): the CLI and MCP have no rename/move/delete/add-file commands or
  tools yet (docs/spec/03-agents-mcp-cli.md); a follow-up when agents need them.
- Desktop file drops: the window now has Tauri's `dragDropEnabled` off (R-3.6.64), so drops reach
  the page; to be confirmed on Windows and macOS builds (no e2e drives an OS drag).
- Tauri mobile maturity is the main stack risk. Capacitor is the fallback (stack decision).

## How to resume

1. Read `.agents/README.md` and the files it lists.
2. Check out your branch; `discipline work` prints (or creates) its work file. Continue from its
   continuation point.
3. Run `mise install`, then the gate (`make check`) to confirm the tree is green, and check the review state.
