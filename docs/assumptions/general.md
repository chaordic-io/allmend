# Assumptions: questions no proposal owns

Questions about code no proposal's task changed (found by the review loop).

<!-- Questions the spec didn't settle while the code they concern was built. Each was built on the recommended option
(ticked), unless it is marked blocking. To answer, tick the question: with the ticked option unchanged it
confirms what was built; tick another option instead (and untick the built one), or "Other:" with a few
words, to have it changed. Agents process answered questions into decisions and move them to Settled.
Reference: /discipline:working, "Deciding, assuming, asking". -->

## Open

- [ ] **A2. Files copied into the vault are left unlinked, and the user is not told which ones, when the following set_description fails** — built (app/src/shell/tasks/CaptureRowForm.tsx:126)
  Review (behaviour): No rule in the spec covers what the user is told when files were copied into the vault but the write that links them from the task's description fails, whether in the opened task or after a task is added. The note editor's existing 'attach.notLinked' text says the note 'was closed', which would be false for a task.
  - [x] A new toast 'attach.taskNotLinked' that names the unlinked files and the task's title, written for all 12 locales. The row error appears only when the capture itself fails. _(recommended, built)_
  - [ ] Reuse 'attach.notLinked' as it is (its 'was closed' wording would be wrong here)
  - [ ] Keep the generic error on the emptied row (current behaviour)
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/tasks/CaptureRowForm.tsx", "lens": "behaviour", "title": "Files copied into the vault are left unlinked, and the user is not told which ones, when the following set_description fails", "unit": "app-ui-tasks"} -->

## Settled

- A1. E6: the update signing key is handed to the whole bundle build, where every npm package and crate build script runs, and to any branch that can dispatch the workflow → One signing job runs only for tags in the `release` environment, and the owner moves the secrets into that environment and limits it to v* tags (built) (product owner, 2026-12-12) → docs/decisions/2026-12-12-the-release-environment-holds-the-update-key-and-admits-only.md
