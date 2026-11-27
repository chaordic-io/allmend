# Status (last updated 2026-11-25)

<!-- A snapshot, rewritten in place. Budget: 150 lines (`discipline handover`). -->

## Roadmap (in the user's order)

The phases in docs/SPEC.md section 7, as discussed with the product owner on 2026-11-25:

0. **Set up** (discipline bootstrap): done. Decision:
   docs/decisions/2026-11-25-working-method-set-up-with-discipline-0-5-0.md.
1. **Local core:** vault-core (format, index, query), CLI, stdio MCP, desktop app on a local folder. Accepted (docs/proposals/local-core.md); building: step 1 done, step 2 next.
2. **Sync server:** `vaultd`, with S3-compatible object storage as the authoritative store (SeaweedFS locally) and SQLite for accounts; web client included. docs/proposals/sync-server.md, awaiting §Q 1. Decision: docs/decisions/2026-11-25-object-storage-is-the-authoritative-store-for-vault-data-the.md.
3. **Mobile:** iOS and Android shells, capture, widgets, notifications.
4. **Sharing:** members, roles, `@assign`, Today across vaults, Postgres, SaaS deployment.
5. **Later:** direct client-to-store sync (same layout), live co-editing, comments, calendar feeds, E2EE vaults.

## Branches in flight

Not kept here: each branch's work file says who works on it, its roadmap item and what it owns, and
`discipline work --list` gathers them from git.

## State of the default branch

- **Built and verified:** Cargo workspace with a `vault-core` skeleton. Gate `make check` (fmt, clippy -D warnings, llvm-cov ≥ 90% lines, cargo-deny, jscpd, discipline check) passes.
- **Review:** `discipline review status` / `open`. Nothing to review yet.

## Open questions for the user

The product owner answers all of these.

- **docs/proposals/sync-server.md §Q1:** should the server's vault store be S3-compatible only
  (recommended), or also support local disk? Currently marked as assumed in docs/spec/05-server.md.

### Assumptions from the build

See `docs/proposals/build-assumptions.md` §Q: one batch for the product owner, recommended option
first. `discipline assumptions` lists the spec markers.

## Follow-ups and known issues

- Mobile file access (phase 3):
  - Android: a user-picked folder is a content URI, not a filesystem path, so it needs an `Fs` adapter over Tauri's Android storage plugin.
  - Phones need change detection by rescan (on foreground and on a timer), since `notify` is desktop-only.
  - iOS builds need macOS and Xcode, so they run in CI only.
- Merge limits (no text lost, but untidy): a task without an id whose title and heading both change can appear twice; a description edit on one side plus a move on the other duplicates the task line.
- The sync HTTP transport (feature `http`, rustls with aws-lc-rs) doesn't cross-compile without a C toolchain. Verify it in the mobile CI builds (NDK, Xcode), or switch to the `ring` provider.
- Web bundle: adding binaryen (`wasm-opt`) to mise.toml could take the .wasm from 860 KB toward about 690 KB gzipped.
- Remote MCP catches up every vault in a token's scope on each request, one store listing per vault. Fine for a few vaults; for many, pass the targeted vault into `Resolver::caller` (a vault-mcp change).
- Tauri mobile maturity is the main stack risk. Capacitor is the fallback (stack decision).

## How to resume

1. Read `.agents/README.md` and the files it lists.
2. Check out your branch; `discipline work` prints (or creates) its work file. Continue from its
   continuation point.
3. Run `mise install`, then the gate (`make check`) to confirm the tree is green, and check the review state.
