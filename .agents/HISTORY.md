# History

The order in which things were built. The reasoning for each item is in `docs/decisions/`
(indexed in `docs/DECISIONS.md`); this file is the timeline that ties them together.

**Sessions read the last three entries;** the older ones are reference. Keep each to a few lines with
pointers, not a retelling. Past the budget (200 lines), move the oldest entries to `docs/history.md`
and leave one line here pointing to it.

<!-- One bullet per phase, feedback round or merged branch, added at the end (the file is merged with
git's union driver, so entries from different branches are both kept): the date range, what was built,
the decisions it produced (pointers into docs/decisions/), and the verification at its end (gate,
end-to-end and smoke numbers). Example:

- **<date>, kickoff.** What the product is; the stack and why; the quality gate and review loop set up.
- **<date>, first build (branch `feature/invoices`).** Features built; suites added.
- **<date>, feedback round.** The user's findings, grouped by area, each with its decision.
-->

- **2026-11-25, kickoff.** Product designed with the product owner (purpose, platforms, sharing,
  hosting, projects, locales); detailed design in docs/spec/; stack chosen (Rust core, Tauri 2, React,
  axum); discipline 0.5.0 set up with the gate and CI. Decisions: docs/decisions/2026-11-25-*.md.

- **2026-11-27, MVP+ round (committed as c482b1b by the product owner).** 4 review answers; UX
  feedback (Tasks · Notes tabs, date picker + Date format, one "+" control, project folders in the
  tree, empty folders, capture date order, week_start); the Mimirbase rename; deploy/.env.example
  tracked again; the editor round (toolbar, styling per keystroke, lists, Mermaid), CRLF kept,
  Mermaid CSP errors gone, the 8 editor answers, the Swedish date order. Decisions:
  docs/decisions/2026-11-27-*.md.

- **2026-11-28, Round 2 and projects by marker (uncommitted on main).** Round 2 (AGENTS.md guide v2,
  file names in the tree, Print/PDF, editor fixes, 15 code languages; folder click opens its
  index.md) verified 00:45. Projects by marker (decision 2026-11-28-projects-are-folders-marked-…):
  no projects folder, Mark/Unmark as project, New project asks for a folder; podman ran out of locks
  from 1,692 volumes our test containers leaked since 11-25 (removed with the product owner's OK;
  leak fixed in test-support engine.rs); review runs wf_221e622f-303 + wf_eb84732c-043; verified
  10:20. Morning answers (decision 2026-11-28-morning-answers-…); procedures, project archiving,
  claim modes, task-title links and insights decided.
  Queue 2a (task-title links open, the rest edits, Mod+Enter; viewer skip of the AGENTS.md
  refresh with the role kept in local sync state; review question closed) verified 11:15: review run
  wf_57f84988-c8e (9 fixed), e2e web 77 + desktop 38 (the links journey fixed), AppImage 11:14.
  Search step 1 (Tantivy ranked search, quick open, search page with Save as view, literal find and
  replace; CLI and MCP) built by an agent 11:25–12:00, reviewed in runs wf_5f29b6eb-1e7 and
  wf_399fbf81-94c (27 fixed); its web e2e found a quick-open Enter race (fixed with a test) and gaps
  in the e2e locator; its desktop e2e found the note editor vanishing on desktop (being debugged).
  The "vanishing editor" was the desktop driver's waitForText (editor is in a shadow root); `or` in
  search became a ranked OR (decision 2026-11-28-or-in-search-…); review run wf_0dac8cb2-5fc fixed
  the quick-open Enter fix's own gaps. Search step 1 verified 15:01: e2e web 83 + desktop 41,
  AppImage 15:00.
  Queue 2c (missing-link message, editor web links, key hint, empty `type:`, vault purge after 30
  days with restore; decision 2026-11-28-the-vault-purge-runs-with-gc-…; migration 0005) verified
  16:20: review runs wf_dc8e9de4-f17 + wf_cf8c546c-d42, e2e web 83 + desktop 41, smoke, AppImage.
  Step 3 (statuses `@status`, priority high/medium/low, project archiving with a status filter;
  new vaults write statuses in the creator's language; decisions 2026-11-28-tasks-get-in-between-…,
  -done-and-archived-…, -new-vaults-write-their-statuses-…) built by agents, reviewed (4 runs), its
  e2e found a pre-existing sidebar Projects-list bug (fixed) and two driver/helper gaps; verified
  19:51. Test build 1 handed over for the product owner's commit.

- 2026-11-28 22:12: test build 1b. The product owner's two faults in test build 1 fixed: the status
  menu offered To do and Done against their 2026-11-27 words (decision 2026-11-28-the-status-menu-
  offers-only-…), and the sidebar's Projects filter overflowed (now a menu button). Also: Tasks/Notes
  tabs fit every locale; a ProjectStatus test race; desktop e2e builds its locales (LOCPATH).
