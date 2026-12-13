# Assumptions: questions no proposal owns

Questions about code no proposal's task changed (found by the review loop).

<!-- Questions the spec didn't settle while the code they concern was built. Each was built on the recommended option
(ticked), unless it is marked blocking. To answer, tick the question: with the ticked option unchanged it
confirms what was built; tick another option instead (and untick the built one), or "Other:" with a few
words, to have it changed. Agents process answered questions into decisions and move them to Settled.
Reference: /discipline:working, "Deciding, assuming, asking". -->

## Open

- [ ] **A2. When a file is copied into the vault but can't be listed on its task, what is the user told?** — built (app/src/shell/tasks/taskFiles.ts, `useAttachFiles`)
  Since decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list the core copies the file and lists it in the task's `Context:` list in one call; if the listing write fails after the copy (the note changed on disk meanwhile, a disk error), the copy stays in the attachments folder, linked from nowhere. Reworded 2026-12-13 from the earlier question about the description write, which no longer happens.
  - [x] The toast says the file couldn't be attached, with the reason ("Couldn't attach plan.pdf. …"), as for any refusal; the copy stays, and `allmend lint` lists it as an unused attachment. _(recommended, built)_
  - [ ] Remove the copy again when the listing fails
  - [ ] Say that the file is in the vault but not on the task, naming it
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/tasks/CaptureRowForm.tsx", "lens": "behaviour", "title": "Files copied into the vault are left unlinked, and the user is not told which ones, when the following set_description fails", "unit": "app-ui-tasks"} -->

- [ ] **A3. E9: if attaching fails after the task is captured, the row shows an error as if the task was not added, and the picked files are dropped** — built (app/src/shell/tasks/CaptureRowForm.tsx:127)
  Review (behaviour): The wording of the toast shown when picked notes, or the new note, can't be attached after the task was added. This adds a new catalogue key, attach.notesFailed, in all 12 locales.
  - [x] One toast: 'Task added, but these couldn't be attached to it: <names>. <reason>', where the names are the note titles and 'New note' _(recommended, built)_
  - [ ] One toast for each note that failed
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/tasks/CaptureRowForm.tsx", "lens": "behaviour", "title": "E9: if attaching fails after the task is captured, the row shows an error as if the task was not added, and the picked files are dropped", "unit": "app-ui-tasks"} -->

- [ ] **A4. The attached card's × is hidden on touch devices but can still be tapped, so tapping a card's corner removes the attachment** — built (app/src/styles.css:1439)
  Review (behaviour): Should the attached card's × also get a 44px hit area on touch screens? Its card is small, so a 44px × would cover the card's name.
  - [x] Always show the × where there is no hover, at its current size _(recommended, built)_
  - [ ] Always show it and also make it 44px under (pointer: coarse)
  - [ ] Other:
  <!-- review: {"file": "app/src/styles.css", "lens": "behaviour", "title": "The attached card's \u00d7 is hidden on touch devices but can still be tapped, so tapping a card's corner removes the attachment", "unit": "app-ui"} -->

## Settled

- A1. E6: the update signing key is handed to the whole bundle build, where every npm package and crate build script runs, and to any branch that can dispatch the workflow → One signing job runs only for tags in the `release` environment, and the owner moves the secrets into that environment and limits it to v* tags (built) (product owner, 2026-12-12) → docs/decisions/2026-12-12-the-release-environment-holds-the-update-key-and-admits-only.md
