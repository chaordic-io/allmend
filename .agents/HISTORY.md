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

- **2026-11-25 to 2026-12-09 (assumptions confirmed, desktop driver fixes):** moved to docs/history.md (kickoff through task comments, the chosen vault, the owner confirming every assumption, the first CI fixes, the CLI's 8 MiB thread, CI scale budgets, README screenshots, reorganising notes).

## 2026-12-09: Large single vaults and large multi-vault setups

- Owner: "We should make sure that it works on large single vaults, and large multivaults". `make perf`
  and `make scale` measure five large vaults too (app/scripts/perfVault.ts `--vaults`, core call log
  app/src/core/callLog.ts, `scale:` cases, R-3.6.154 budgets enforced for both).
- Desktop: remembered vaults open in parallel, PDFs read after startup (startup with 5 vaults
  4.64 s → 1.5 s); the folder scan runs every minute only where the watcher works (R-3.6.87, assumed);
  lean unreviewed count, `suggest` limit, all-vault reads in parallel (idle CPU 4.2% → ~1%).
- UI: reloads follow the vault that changed, bursts merge within 100 ms, link states kept per vault
  (outside change 9 → 4 calls, place switch 6 → 1); `[[` suggestions 20 ms after a key, best 50
  (125 → ~40 ms per key).
- Web: the 3 s refresh walks the folder beside the client's queue, a walk overlapping a write is not
  used (R-3.12.3); WebKit 5 vaults p95: open a project 395 → 138 ms, `[[` 331 → 50 ms.
- bundle-smoke: apt installs once more after fresh lists (Ubuntu's security mirror mid-publish: 404).
- Five decisions 2026-12-09-*. Open: Today across 5 large vaults on the web ~225–256 ms (budget 250;
  query ~175 ms in WASM); desktop priority and tree-toggle single outliers; Windows keeps the 2 s scan.

## 2026-12-09: Today across several large vaults on the web

- The all-vault task list merged ~2,500 rows by handing them back into WebAssembly as objects (path
  NFC per row) and out again field by field. Now `queryTasksText` + `mergeTaskResults(vaults, texts)`
  as JSON text; `VaultPath::new` keeps a path the NFC quick check passes (property test).
  Today with five vaults, p95: Chromium 241 → 172 ms, WebKit 256 → 199 ms; every five-vault budget
  passes on both engines. Decision 2026-12-09-task-lists-of-several-vaults-merge-as-json-…
- perf.e2e.ts: per-sample detail in the results; PERF_PROFILE=1 profiles Today with five vaults.

## 2026-12-09: Procedures explain themselves (proposal steps 1–2); desktop clicks wait for a still element

- Owner: guidance for procedures, "I think 1-5 tbh", then "Procedures: your recommendations."
  Proposal docs/proposals/procedure-guidance.md (accepted); decision 2026-12-09-procedures-explain-….
- Before there are any, a project's Procedures tab and the Start procedure picker say what a
  procedure is, with New procedure and the "Mark as procedure" hint (R-3.6.117–119).
- New procedure is one core op (`create_procedure`, one change, one undo) that writes a worked
  example in the app's language (R-3.1.90; 12 texts in crates/vault-core/src/vault/procedure_example/,
  each lint-clean and runnable, tested per locale). Mark as procedure never adds it.
- Desktop e2e driver: a click waits until the element is at the same place on two checks in a row
  (a section drawn above moved the Settings radio between the check and the click).
- Also committed: docs/proposals/headless-sync.md (owner's `allmend login` + pick or create a vault).
- Next: proposal steps 3–8 (cheat sheet and problems in the side panel, "/" entries, run preview).

## 2026-12-10: Procedures say how they are written and what is wrong (proposal steps 3–4); the smoke no longer hangs on Podman

- Side panel of a procedure note: a cheat sheet (step, decision, section, input, relative date)
  with Hide/"?" remembered per device, and the procedure's problems with line numbers, from one core
  check (`procedure_check`, R-3.10.52) that shares lint's problem function (R-3.6.165). Start
  procedure shows only once the note is saved as a procedure (assumed 2026-12-09, not confirmed).
  Decision 2026-12-09-the-procedure-check-shares-lint-s-problem-function-….
- deploy/smoke.sh hung 12 h: `docker start -a` behind Podman 5.7 never closed after the container
  exited 0. Now start + bounded `docker wait` + logs; deploy/smoke.test.sh (fake docker, in
  `make check`) fails on the old script.
- Follow-up: a section link whose heading is gone still renders as a working chip in the editor.
- Next: proposal steps 5–8 (edit_procedure, "/" entries, run preview, e2e and spec review).

## 2026-12-10: New vaults ask whether to add the starter templates; the owner confirms the Start button

- Owner, 2026-12-10, "agree with recommendations": the "Make … a vault?" question has "Add starter
  templates" (ticked at first: assumed 2026-12-10, not confirmed, R-3.6.149); unticked, the vault
  gets no templates folder at all. `allmend init --no-templates` does the same (R-3.3.3, R-3.3.121).
  One core path, `init_choosing_starters`; the browser vault and a folder given on the command line
  keep the templates. Decision 2026-12-10-new-vaults-ask-whether-to-add-the-starter-templates-….
- R-3.6.165: Start procedure only once the note is saved as a procedure, confirmed (decision
  2026-12-10-start-procedure-in-the-writing-guide-…).
- Review loop: 6 found, 6 fixed; among them deploy/bounded.sh, as macOS has no `timeout` for the smoke's test.
- Next: procedures proposal steps 5–8.

## 2026-12-10: "/" Decision, Section and Input in a procedure (proposal steps 5–6); notes on white

- In a procedure note, "/" offers Decision, Section and Input after Task (R-3.6.99); each is one
  editor change from one pure core call, `edit_procedure` (R-3.10.53; properties, fuzz target
  procedure_edit), checked to leave the note a procedure with no new problem. Input asks for a
  name at the "/" and adds it to `inputs:` (comments and order kept). The cheat sheet ends "Type /
  for Decision, Section and Input." Where a block goes, a mapping `inputs:` and the refusal
  message are assumed 2026-12-10. Decision 2026-12-10-the-slash-procedure-items-are-one-pure-….
- Owner: notes on white in every light colour scheme (a `paper` token; dark unchanged; R-3.6.155;
  decision 2026-12-10-notes-are-shown-on-white-in-every-light-colour-scheme).
- Review loop: 10 found, 11 fixed (a dropped `inputs:` comment, an underflow, an unchecked column,
  the format layer's applier reused, a UTF-8 boundary test); second pass clean, 181/181 pairs current.
- Next: proposal steps 7 (run preview in the Start dialog) and 8.

## 2026-12-10: the Start dialog previews the run (proposal step 7); the owner confirms the open assumptions

- "Start procedure" shows a Preview below its fields (R-3.6.118): title, "Goes to <place>", the
  steps with the values filled in and dates in the user's format, decisions with their options,
  and each branch behind a closed "Then: <section>" button. It follows typing (150 ms), never
  shows a stale answer, and writes nothing. Core `preview_run` (R-3.10.54) runs `start_procedure`
  without applying it, so preview and run can't disagree (property test). Assumed 2026-12-10:
  branch dates as if decided today, a section already open named not reopened, no stale preview
  while a value is refused, `@` tokens dropped from titles. Decision 2026-12-10-the-run-preview-….
- Owner, "Agree with recommendations on the open items": assumptions of 2026-12-09/10 confirmed
  (decision 2026-12-10-the-owner-confirms-the-assumptions-of-2026-12-09-and-2026-12).
- Review loop: 11 found, 10 fixed, 1 rejected; the long-preview e2e first measured before the
  preview arrived (its wait matched the note's own text) and now waits in the preview.
- Next: proposal step 8; the Start dialog's intro needs space before the first field.

## 2026-12-10: procedure guidance complete (proposal step 8)

- One end-to-end journey over the whole guidance (the brief, New procedure's example and cheat
  sheet, the Start preview and the run, deciding Yes, "/" Decision, a deleted section shown as a
  problem); the journeys share helpers and wait inside the dialog's preview. The Start dialog's
  intro has room before its first field. Spec reviewed against the code (R-3.6.118, R-3.6.99,
  R-3.10.53, 06-ux.md); docs/proposals/procedure-guidance.md is built.
- Open: CI's gate failed on a71401e in `mcp_session_database_failures_are_logged_once::sqlite`
  (passes locally, also under coverage); the panic message is needed.
- **2026-12-10 (follow-ups):** a section link whose heading is gone draws as a missing link and still
  opens the note (R-3.6.96, `link.chip.missingHeading` in 12 catalogues); a note's "Linked from" leaves
  out its own links to itself and its headings and lists a line once (R-3.6.166; MCP `backlinks`
  unchanged); the owner confirmed the run preview's assumptions (f)–(i). Decisions
  2026-12-10-a-section-link-…, 2026-12-10-the-owner-confirms-the-run-preview-…. Verified 21:28.
- **2026-12-11 (one batch):** task descriptions where tasks are added and edited in place, and the
  first line under each row (R-3.6.167, proposal task-description-field, decision 2026-12-11-tasks-
  get-a-description-field-…; capture `description` R-3.10.8; the panel's box drops blank lines);
  CI: the Windows CLI names the vault's local files with `\` throughout, the gate installs every
  rust-toolchain.toml target (portability); Kiritimati's skipped day in the ready property test.
  Small fixes are batched into verified points from now on (owner). Verified 10:39.
- **2026-12-11 (second batch):** a task needs a title: saving with only a description marks the title
  and keeps the box (R-3.6.158, R-3.6.167, decision 2026-12-11-a-task-needs-a-title-…); "Linked from"
  shows each line as text (R-3.6.166, assumed); a procedure block that would take an indented line
  below it is refused (R-3.10.53, assumed); serde 1.0.230 (1.0.229 yanked, CI gate) and `make deny`
  fetches the index first. Verified 13:29.
- **2026-12-11 (mac-bundles, merged 0ff48b1):** Mac bundle built and checked on a Mac (`make
  bundles`/`bundle-smoke`, also in release.yml); no licence prompt on dmg or msi; Intel Macs dropped;
  sync notice says Allmend works with iCloud Drive and the like; fixed Connect's Undo through a linked
  folder and macOS EINVAL on a lock record; the gate runs on macOS. Decisions 2026-12-11. Verified 18:25.
- **2026-12-12 (auto-update, for 0.1.1):** the desktop app updates itself from GitHub's latest
  published release after asking (R-3.6.168; proposal auto-update.md; decision 2026-12-11-the-
  desktop-app-updates-itself-…): Settings → Updates with "Check for updates automatically" (on,
  per device) and "Check now"; checks 10 s after start and daily; Install and restart / Later /
  Skip; AppImage, Mac app and msi in place, deb/rpm get the release page; editors saved first;
  signatures bound to the version (`requireSignedVersion`). release.yml: the key only in a
  tag-only `sign` job in the `release` environment (decision 2026-12-11-the-update-key-is-given-
  to-one-…; owner moves the secrets there), latest.json from app/scripts/updateManifest.ts. Also:
  the outline's current heading after a jump up on WebKit (2 px slack, was failing at HEAD), the
  desktop sync-notice e2e on the Mac commit's wording, Makefile BUNDLE_OS/BUNDLE_OUT. Review loop:
  3 runs, 16 found, 15 fixed, 1 rejected. Container rebuilt: `make setup` and the compose plugin
  reinstalled. Version still 0.1.0 (bump after the owner publishes 0.1.0).
- **2026-12-12 (0.1.1 prepared):** the owner published 0.1.0 and set up the `release` environment
  (decision 2026-12-12-the-release-environment-holds-the-update-key-…; steps in
  docs/update-signing-key.md). Version 0.1.1 everywhere (both Cargo.lock files), release notes
  docs/release-notes/0.1.1.md with a claim test, CHANGELOG, README. Verified 16:55 (gate, bundles,
  AppImage 0.1.1 start, review clean). The owner tags v0.1.1.
- **2026-12-12 (CI timing budgets):** CI's gate failed the WASM frame budgets on GitHub's runner
  (18.8 ms vs 16; ~9 ms here). Owner: "Yes, go ahead": every TypeScript timing budget goes through
  `withinBudget` (crates/vault-wasm/js/test/budget.ts), which CI's `ALLMEND_SCALE_BUDGETS=report`
  only reports; enforced in `make check` here; guards: only check.yml sets it, no bare time bound
  in tests (`Not a budget` marks wide-margin guards). Decision 2026-12-12-ci-reports-the-
  typescript-timing-tests-times-too. Review 2 found 2 fixed; gate green.
- **2026-12-12 (0.1.2, task descriptions on request):** owner: the description box was "hideous"
  and unclear to leave; follow Todoist's pattern. Adding shows the title alone with "Description"
  and "Attach file…"; editing a title in place is the title alone (a typed description was lost
  there on a click away); the opened task reads the description as text with its files, edited
  with Edit/Save/Cancel (leaving saves); rows show a paperclip count (core `TaskRow.attachments`).
  Proposal task-description-ux.md; decision 2026-12-12-a-task-s-description-is-added-on-request-
  and-edited-in-the-o (supersedes the 12-11 box). Assumed: general#a2 (unlinked files toast).
  Version 0.1.2, release notes. Review 9 found, 8 fixed (WebKit Cancel saved), 1 assumed; gate,
  e2e web 229 / desktop 128, bundles, AppImage 0.1.2 green 22:27.
- **2026-12-13 (0.1.2, attach unified):** owner: unify "Attach file" with "Link a note"; "yes to
  all, but should be visible similar to todoist attachments when clicking in"; "consistent across
  cli and mcp". Files now go into the task's `Context:` list with its notes (core
  `attach_to_task`, used by the app, `allmend attach --task`, MCP `add_attachment` with `task`);
  one Attach menu (File…, Note…, New note); the opened task shows "Attached" cards; `get_task` /
  `show` list attached files and notes; the row count is both. Decision 2026-12-13-a-task-s-files-
  and-notes-are-attached-in-its-context-list. Review 29 found, 27 fixed, 1 rejected, 2 assumed;
  gate, e2e web 229 / desktop 128 (after a one-off WebKit renderer crash, unexplained), bundles,
  AppImage green 11:29.
- **2026-12-13 (CI fixes, 0.1.2 released):** a SQLite test renamed a column back on another pooled
  connection whose cached schema predated the rename ("no such column"; reproduced with two plain
  connections): both renames on one connection. GitHub's runner image had a packages.microsoft.com
  apt source answering 403: every CI apt step drops it (`scripts/setup.sh --ci-apt-update`).
- **2026-12-13 (0.1.3):** owner after updating to 0.1.2: "editing a task in the task view looks
  different from creating one". Editing in a list opens the add box filled in (title, description
  loaded first, Attach, status, Cancel/Save; focus leaving keeps it; only changed fields written;
  the row stays rendered in long lists). Settings → Updates shows the version (untagged builds say
  "development build", general#a6) and "Last checked …"; the owner keeps once a day with no retry
  (0.1.1 gave no prompt at a start after 0.1.2 was published; cause not found: same code path as
  Check now, no log kept). Decision 2026-12-13-editing-a-task-in-a-list-opens-the-same-box-as-
  adding-one-fi. Review 5 found, 4 fixed, 2 assumed; the fixer's French lacked no-break spaces
  (caught by the gate). Gate, e2e web 229 / desktop 128, bundles, AppImage green 15:39.
  Then the update offer closes only by its buttons (Escape and a click beside it did "Later", a
  likely way 0.1.1's start-up offer was lost; owner: "It should show until accepted or
  dismissed"); decision 2026-12-13-the-update-offer-stays-until-one-of-its-buttons-is-chosen; tag
  v0.1.3 moved to it. Gate 16:17–16:33, e2e web 229, desktop 128, bundles, AppImage 16:54.
