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

- **2026-11-25 to 2026-12-04:** moved to docs/history.md (kickoff through the owner's pre-0.1.0 requests).

## 2026-12-06/07: task comments and notes, the chosen vault, build-only setup

- Task comments: a `Comments:` list under the task (author, local time; multi-line), add/edit/
  delete own through the app's thread, MCP `add_comment`/`edit_comment`/`delete_comment`, CLI
  `allmend comment [--edit|--delete N] [--expected]`; `Log:` read as comments; guide v23 (R-3.1.89,
  R-3.3.123, R-3.10.51, R-3.6.162–164). Task notes: Link a note…, New note for this task, `[[` in
  capture fields (R-3.6.159–161). Proposal docs/proposals/task-comments-and-notes.md (§Q assumed).
- The vault chosen in the vault menu applies to every view, Notes included, kept per device; new
  things go to it (`AppState.target`); Close per vault (R-3.6.149; decision 2026-12-07-the-vault-chosen-…).
- `make bundles` and other build targets install only what building needs (decision
  2026-12-03-the-build-installs-… amended). serde_json 1.0.157 (RUSTSEC-2026-0649/0650).
- Verified 2026-12-07 11:28: 3 review loops clean; check; e2e web 211, desktop 118; smoke;
  bundles; bundle-smoke; AppImage 124. Two French vitest flakes seen once each, not reproduced
  (work file).
- (same day, evening) Agents claim, take next and complete a task only once it is ready: from its
  `@start`, else its `@due`, a date from local midnight, a time from its instant (owner); people
  unrestricted; refusal `claim_refused` `not_ready` with `ready_at`, CLI exit 7, `force` overrides;
  guide v24 (R-3.3.79; decision 2026-12-07-agents-claim-take-next-and-complete-…). Verified 17:33:
  review loop clean; check; e2e web 211, desktop 118; smoke; bundles; bundle-smoke; AppImage 124.
- (same day, night) An agent completes only a task it has claimed (owner): `not_claimed` with the
  holder, CLI exit 7, `force` overrides; a subtask needs its own claim, and a parent is refused
  while anyone else holds an open subtask; guide v25 (R-3.3.79; decision
  2026-12-07-an-agent-completes-only-a-task-it-has-claimed). allmend-server installs its signal
  handlers before startup and a second signal stops it at once (R-3.8.16); the flaky process test's
  root cause (port handed over, lazy handlers) fixed. Verified 20:59: review loops clean; check;
  e2e web 211, desktop 118; smoke; bundles; bundle-smoke; AppImage 124.

## 2026-12-08: every assumption confirmed by the owner

The owner: "agree to all assumptions." The 184 `(assumed …, not confirmed)` markers in docs/SPEC.md,
docs/spec/ and docs/proposals/ now read `confirmed 2026-12-08`; decisions say `assumed <date>, confirmed
by the owner 2026-12-08`; the six agent-alone product decisions are `decided-by: together`. Decision
2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08. Docs only; verified 10:24
(review loop clean, make check, e2e web 211 and desktop 118, smoke, bundles, bundle-smoke, AppImage).

## 2026-12-08: CI fixes

The owner's CI report: the gate ran out of disk building the coverage target (the workflow now frees
the runner's unused SDKs and Docker images, about 30 GB, printing `df` before and after); cli-windows
refused the runner's own credentials file because `icacls /save` writes the computer's Administrator
as `LA` (the read-back now takes `LA`/`LG` only for this computer's own account; R-3.3.61, decision
2026-11-27-the-cli-credentials-file-… amended). Verified 11:12; the Windows path is confirmed by CI only.

## 2026-12-08: the CLI runs on an 8 MiB thread (cli-windows)

With the credentials check fixed, cli-windows showed every `allmend` run of the debug build
overflowing Windows' 1 MiB main-thread stack (clap's derived parser took 942 KiB in one frame;
release about 110 KiB). The CLI now runs on its own 8 MiB thread named `main`; regression test
under `ulimit -s 1024`; the tests' environment is one helper (`pinned`). Decision
2026-12-08-the-cli-runs-on-a-thread-with-an-8-mib-stack-on-every-os. Verified 13:28.

## 2026-12-08: CI reports the scale budgets; the reference machine enforces them

CI's gate reached `make scale` and failed 6 of 7 benchmarks on time only (GitHub's runner 1.2-2x
slower). Owner chose: every scale benchmark checks its times through `test_support::bench::within`;
CI sets `ALLMEND_SCALE_BUDGETS=report` (results still asserted, over-budget times printed, shown
with `--show-output`); `make check` here enforces them; the naming test refuses bare time asserts.
SPEC section 6; decision 2026-12-08-ci-reports-the-scale-benchmarks-times-the-budgets-are-enforc.
Verified 15:04.

## 2026-12-08: description box holds the prose; `[[` ranks titles first

- Owner: "recommendations". The task details' description box shows and edits only the prose;
  `set_description` keeps the Comments/Log/Context lists, the Outcome and a run's Inputs byte for
  byte (format/prose.rs; R-3.1.61; decision …-description-box-holds-only-the-prose). Fixes a refused
  edit and comments deleted by clearing the box.
- `[[` suggestions: titles starting with the typed words first, then titles containing them, then
  body matches; the note being edited is left out (index/suggest.rs; R-3.2.24, assumed order;
  decision link-suggestions-put-title-matches-first-…).
- Load flakes: the PDF one-shot status test gives its file a future time; the lease two-breakers
  test uses a 2 s lease. Review loop: CRLF prose edits keep their endings, plus two test gaps.

## 2026-12-08: README screenshots

- Owner: "Yes". The README's placeholder became the Today view (light or dark with the reader's
  theme) and a poster linking to allmend.app; "A look around" shows four more stills of a made-up
  demo vault. Seven WebP files in docs/images/, 330 KB in all.

## 2026-12-08: Reorganising notes

- Owner: "We should support this, likewise, drag and drop reorg in the notes tree… minimal
  surface". MCP `move_path` (move or rename a note, file or folder; links rewritten) and
  `delete_path` (`recursive` for a non-empty folder; `redirect_to` points links at the kept note, the
  merge), R-3.3.124–126; CLI `note delete --redirect`, `folder move`, `folder delete`. A folder delete
  that fails part-way undoes itself (tree too); the views and attachments folders are refused.
  Folders can be dragged in the notes tree (R-3.6.42). Decision 2026-12-08-agents-reorganise-a-vault-…;
  proposal docs/proposals/reorganising-notes.md. Assumptions marked in the spec.

## 2026-12-09: Assumptions confirmed; desktop driver fixes

- Owner: "I think your decisions are fine": the 13 markers of 2026-12-08 read "confirmed 2026-12-09".
- allmend-server MCP test: a folder move and a redirected delete reach the store's manifest and blobs.
- Desktop e2e driver (app/src/test/e2e/drivers.ts): read-only scripts ask again on WebKitGTK's
  "Could not parse script result"; a click scrolls the element into view and clicks only when the
  point at its in-view centre is it (in its own shadow root) or its label. Two one-off failures
  in the gate chains (procedures, colour scheme) were these.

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
