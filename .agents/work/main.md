---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "Phases 1–2 built; MVP round (projects/tasks/notes UX, language setting); then rename to Mimirbase, commit, version history"
owns: []
---

# Work on `main`

## Continuation point (start here)

Phases 1 and 2 are built and reviewed (product owner, 2026-11-25: "do phase 1 and phase 2 in full now").
Report doc: https://claude.ai/artifact/88wegWcSanHSqHt3ieU7EN (Claude Docs project 39cbdb27-…).

Done 2026-11-27 (all in docs/decisions/2026-11-27-*):
- The report's 45 questions and 103 assumptions applied (all "Take the recommendation", Q5 own answer:
  vault in UTC, display in the device zone); review runs 6–8 brought 173/173 pairs current; gate, e2e
  and smoke green at 10:47; a verified AppImage at 10:52 (target/release/bundle/appimage/).
- Attachments (docs/proposals/attachments.md); projects/tasks/notes UX built after that verified run
  (docs/proposals/projects-tasks-notes-ux.md + its Q-a additions: To do·Done·All, drag to reschedule,
  recurring chip, index.md first); the 5 run-6 answers; compaction keeps merge notes (answered, closed).
  Version history accepted (docs/proposals/version-history.md), not built. Product name **Mimirbase**
  (decision 2026-11-27-the-product-is-named-mimirbase; domains mimirbasehq.com, mimirbase.app,
  mimirbase.dev bought).
- Backlog proposals: calendar.md (dateless passed time -> tomorrow, as built), web-clipper.md
  (answered), business-model.md (clipper option 2; licences, CLA, paid features open).

Next, in order:
1. The review loop over everything since
   10:52, gate, e2e (desktop + web), smoke, verified AppImage: the MVP (product owner: "Let's do a
   verified one").
2. Rename to Mimirbase (`mimirbase` CLI, `mimirbased`, `.mimirbase/`, identifier, docs, catalogues),
   gate + e2e, verified Mimirbase AppImage.
3. MVP reached: tell the product owner; they commit on main themselves.
4. Version history (5 steps), review, gate.

UTC at rest: product owner "Yes, we should do the UTC work for at-rest storage now" (four points
agreed). Brief: scratchpad utc-brief.md; an agent starts when review run 9 ends (same files), then
runs 10+ cover it. App sync comes after the MVP. Positioning written into SPEC §0 ("yes", 2026-11-27).

For the next report: Q8 vs Q15 (exact spelling breaks ties); typed `@id` passes through in capture;
`query` blocks over their own vault?; cli-windows CI is the first Windows build; check the webview
follows a zone change and the pdf.js worker under the Tauri CSP; assumptions dated 2026-11-27
(`discipline assumptions`), incl. the projects round's (no "None" project in the panel; create_folder
writes index.md; `>Note` + `#Name` -> note + @project; `#2027` is a project).

## In progress

- MVP round: projects/tasks/notes UX, language setting, UTC at rest (decision 2026-11-27-task-times-
  are-stored-in-utc-and-shown-in-the-viewer-s-zone; R-3.1.62), run 9's open findings and questions
  (decisions 2026-11-27-case-only-renames-…, 2026-11-27-renames-keep-project-keys-…) all built; no
  questions open. Added: `make clippy` also lints vault-wasm for wasm32; a wasm JS test for the
  browser zone. Run 10 wf_d8aa0908-a70 done (19 found, 16 fixed; 2 questions asked: case-only
  folder rename, renaming a project index.md). Run 11 wf_9e0f13b8-bb9 done 14:51: 173/173 current
  (24 found, 19 fixed; 2 more questions: a second #word in capture, failed case-rename recovery at
  open). 4 questions open for the product owner. Verify 15:01: make check green (496 app + 39 wasm
  tests, 0 clones, 0 vulns), smoke passed; e2e web 12 failed / desktop 6 failed (today's new journeys,
  never run before): fixed (mostly the e2e driver: accessible names, reload/hover/F2/F10 steps,
  isolated desktop profiles; one app bug: Undo of a move left the editor on the moved path), web
  green 5x, desktop 4x. Review run 12 wf_05a7b7e1-3be done (173/173). VERIFIED MVP 15:50 UTC:
  check green (500 app + 39 wasm tests), e2e web 43/3 skipped, desktop 21/2 skipped, smoke passed,
  AppImage built 15:50 (Vault_0.1.0_amd64.AppImage). The 4 open questions answered "yes on all"
  (= recommended; 2026-11-27): apply after the product owner's commit, then the rename, then
  AppImage; then
  verified AppImage (MVP), then the Mimirbase rename, then the product owner commits on main.
- For the report: MCP over stdio uses the vault's zone; rescheduling an offset value rewrites it as
  `Z`; case-only folder renames refused on case-folding storage (assumed).

## Earlier, kept for reference

- Gotchas (in .agents/ENVIRONMENT.md): stale llvm-cov binaries; smoke binds 0.0.0.0 in a container;
  `discipline review answer N` renumbers (answer 1 by title); a `pgrep -f "make check"` waiter matches
  itself (wait on an `EXIT` line); the web e2e driver retries a search or click across a reload.
- Review runs: wf_62602d81-e9f (1), wf_b2a98a3d-a3f (3), wf_43da39e8-992 (4), wf_c2a1ad85-5e8 (5),
  wf_149d4088-73c (6), wf_9d78a90b-9ce (7), wf_cd34362c-124 (8).

## State

- **Done on this branch:** discipline setup, spec and decisions, phases 1 and 2, gate, CI, image, smoke,
  e2e suites, review passes 1–8, the 2026-11-27 answers, attachments, projects/tasks/notes UX.
- **Uncommitted:** everything since the initial commit; the product owner commits on main at MVP.
- **Open questions (this branch only):** the report points above.

## Assumptions to confirm

`discipline assumptions` lists the spec markers (R-3.8.12 dated 2026-11-25; the rest 2026-11-27).
