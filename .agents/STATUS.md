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
   LikeC4 diagrams. Backlog proposals: calendar.md, web-clipper.md, business-model.md.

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
- Tauri mobile maturity is the main stack risk. Capacitor is the fallback (stack decision).

## How to resume

1. Read `.agents/README.md` and the files it lists.
2. Check out your branch; `discipline work` prints (or creates) its work file. Continue from its
   continuation point.
3. Run `mise install`, then the gate (`make check`) to confirm the tree is green, and check the review state.
