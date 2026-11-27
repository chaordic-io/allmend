---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "MVP committed (62f80ec); MVP+ round on main: editor round, review, verified Mimirbase AppImage; then LikeC4, version history"
owns: []
---

# Work on `main`

## Continuation point (start here)

Phases 1–2 built; the MVP (local desktop app) committed by the product owner as 62f80ec. The product
is **Mimirbase** (decision 2026-11-27-the-product-is-named-mimirbase; CLI `mimirbase`, server
`mimirbased`, folder `.mimirbase/`, identifier `app.mimirbase`; crate `vaultd` renamed `mimirbased`,
other crate names kept). The product owner commits on main; I never commit.

Done since the MVP commit (all with spec, decisions dated 2026-11-27, tests):
- 4 review answers; UX feedback (Tasks · Notes tabs, date picker + Date format, one "+" control,
  project folders in the tree, empty folders, capture date order, week_start); the Mimirbase rename;
  deploy/.env.example tracked again (`!deploy/.env.example`, MIMIRBASED_* names, smoke checks it).

- The editor round (toolbar, styling per keystroke, lists, Mermaid), CRLF kept, Mermaid CSP errors
  gone, the 8 editor answers, the Swedish date order.

Next, in order:
1. The product owner commits (verified build ready). 2. Next round, all ACCEPTED: Print and Save as PDF (system dialog, own print layout, Mod+P); the agent
   guide (AGENTS.md managed section, `mimirbase help agents`, MCP instructions/guide, optional
   CLAUDE.md, verify Claude Code); file name and title independent after creation (Rename stops
   rewriting the heading, superseding 2026-11-27-renames-keep-project-keys-…; tree shows file names);
   clicking a highlighted capture phrase turns it back into text (tooltip "Keep as text").
3. Search step 1 (docs/proposals/search-and-rag.md, accepted): Tantivy full text, Mod+O, Mod+Shift+F,
   Mod+F, Save as view, MCP `search`, `mimirbase search`; before LikeC4. Steps 2–4: LATER (product
   owner: "stop at regular search first").
3b. Statuses + priority (ACCEPTED 2026-11-27, "priority: keep as is, but make it into high, medium low,
   instead of 1-4. Otherwise, take your recommendations."): in-between statuses only (`@status(name)`;
   [ ] to do, [x] done, [-] cancelled stay the checkbox), vault-defined in config.toml (defaults In
   progress, Blocked, Waiting), one status menu (To do · statuses · Done · Cancelled; `s` key), the
   checkbox tick unchanged, cancelled greyed+struck with a chip in All/Done, status in Add task/capture/
   rows/panel/markdown, `status:` queries, `group: status`, board view later; priority `@p(high|medium|
   low)` (no priority = absent; capture p1/p2/p3 and !1–!3 map to high/medium/low; keys 1–3).
   After search step 1, before LikeC4.
4. LikeC4 (spike, then self-contained blocks). 5. Version history + retention settings (accepted:
   config.toml history_full_days 30, history_keep_days unset = forever; R-3.3.12 "configurable" is
   not built yet). 6. Later: app sync, calendar view, mobile, sharing (STATUS.md).

For the next report (confirm with the product owner; `discipline assumptions` lists the markers):
Q8 vs Q15 exact-spelling tie-break; typed `@id` passes through capture; `query` blocks over their own
vault?; MCP stdio uses the vault's zone; rescheduling an offset time rewrites it as `Z`; undoing one
file of a folder case rename on case-folding storage refused while others remain; a typed `#tag`
matching the list's own tag counts as it; moving a project's index.md into a non-project folder is
allowed; fixed-format date chips show weekday + full date; remote images not remembered after load;
bare `3/4` is text in capture but a date in the field, and the year rule differs; cli-windows CI is
the first Windows build; check the webview follows a zone change and the pdf.js worker under CSP.

## In progress

- Nothing running. Verified Mimirbase build 22:00 UTC (check 686 app + 51 wasm tests; e2e web 57,
  desktop 28; smoke; review 173/173): target/release/bundle/appimage/Mimirbase_0.1.0_amd64.AppImage.
  Waiting for the product owner's commit (it must include deploy/.env.example, which my `.env.*`
  .gitignore rule left out of 62f80ec), then the next round.

## Earlier, kept for reference

- Gotchas (.agents/ENVIRONMENT.md): stale llvm-cov binaries (after a crate rename: delete
  target/llvm-cov-target and target/coverage-app/llvm-cov-target); smoke binds 0.0.0.0 in a container;
  `discipline review answer N` renumbers (answer 1 by title); a `pgrep -f "make check"` waiter matches
  itself; the e2e drivers give each desktop journey its own tauri-driver profile.

## State

- **Done on this branch:** phases 1–2, the MVP (62f80ec) and the MVP+ work listed above.
- **Uncommitted:** everything since 62f80ec; the product owner commits.
- **Open questions (this branch only):** the report points above; the npm licence exception below.

## Assumptions to confirm

- npm licence check (`make app-licences`, decision 2026-11-27-npm-licences-are-checked-against-deny-toml-s-allow-list):
  robust-predicates 3.0.3 (Unlicense, via mermaid) is let through as an exception, assumed
  2026-11-27, not confirmed; the product owner's licence call, as for MPL-2.0 in deny.toml.
