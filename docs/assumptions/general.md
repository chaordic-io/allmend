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

- [ ] **A5. Asking to edit another task while the edit box holds unsaved changes** — built (app/src/shell/tasks/TaskList.tsx)
  Decision 2026-12-13-editing-a-task-in-a-list-opens-the-same-box-as-adding-one-fi: the box no longer closes when focus leaves it. When another task's title is clicked (or `e` pressed on it) while the open box has changes, something has to give.
  - [x] The focus goes back to the open box, which stays; nothing is lost or written _(recommended, built)_
  - [ ] Save the open box, then edit the other task
  - [ ] Discard the open box's changes and edit the other task
  - [ ] Other:

- [ ] **A6. What Settings → Updates says when the running build is not a tagged release** — built (app/src/shell/updates/Updates.tsx, app/src-tauri/src/commands.rs `is_release`)
  The product owner asked to see the version running "if it is a tagged version" (R-3.6.168). A build counts as the release when release.yml built it from the tag `v<version>` (`ALLMEND_RELEASE_TAG`); a local or untagged build has a version too, but is not that release.
  - [x] Show the version and say it is a development build: "You have version 0.1.3, a development build, not a release." _(recommended, built)_
  - [ ] Show the version line only for a tagged release, nothing otherwise
  - [ ] Show "You have version 0.1.3." for every build
  - [ ] Other:

- [ ] **A7. Should a build that isn't a tagged release show its version the same way as a release?** — built (app/src/shell/updates/Updates.tsx:102)
  Review (behaviour): The owner asked for the version shown in Settings → Updates "if it is a tagged version". Updates.tsx shows `appInfo().appVersion`, which is `CARGO_PKG_VERSION` / tauri.conf.json `version` (0.1.3). That is the same for every build from the tree: a `workflow_dispatch` run of release.yml (bundles kept as workflow artifacts, no tag), a local `tauri build`, or a dev build between releases. All of them say "You have version 0.1.3.", the same as the tagged v0.1.3 release, so the screen can't tell the user whether they're running the release. R-3.6.168 says "a release's version is its tag without the 'v'" but doesn't say what an untagged build shows. The owner's wording reads as conditional, so this may matter to them.
  - [x] Option 3: the shell's app_info reports whether the build came from a version tag (set by release.yml's tag run) and the UI adds a short, localised "development build" marker when it didn't. A tagged release reads exactly as it does now, and an untagged build is never mistaken for the release. Record the answer in R-3.6.168. _(recommended, built)_
  - [ ] Current: every build shows its Cargo/tauri.conf version the same way, tagged or not
  - [ ] Show the version only when the build was made from a matching version tag (the release workflow passes a build-time flag, for example from GITHUB_REF), and show nothing otherwise
  - [ ] Always show the version, and mark untagged builds (for example "0.1.3, development build" or with the commit), with a build-time flag the shell reports in app_info
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/updates/Updates.tsx", "lens": "behaviour", "title": "Should a build that isn't a tagged release show its version the same way as a release?", "unit": "app-ui"} -->

- [ ] **A8. R-3.6.168 still says Settings → Updates always shows "You have version …"; the new development-build line and the `released` flag are not in the spec, not even as an assumption** — built (docs/SPEC.md:4383)
  Review (behaviour): What Settings → Updates should say when the running build is not the tagged release its version names (a local or untagged build). The user asked to see the version "if it is a tagged version".
  - [x] Show the version and say it is a development build: "You have version 0.1.3, a development build, not a release." _(recommended, built)_
  - [ ] Show the version line only for a tagged release, nothing otherwise
  - [ ] Show "You have version 0.1.3." for every build
  - [ ] Other:
  <!-- review: {"file": "docs/SPEC.md", "lens": "behaviour", "title": "R-3.6.168 still says Settings \u2192 Updates always shows \"You have version \u2026\"; the new development-build line and the `released` flag are not in the spec, not even as an assumption", "unit": null} -->

- [ ] **A9. How far ahead should Upcoming's days without tasks reach?** — built (app/src/shell/tasks/groups.ts)
  Owner chose 'every day, always' for gaps (2026-12-18); a far-off date (a typo like 2096) would otherwise fill the list with empty days. Decision 2026-12-18-upcoming-shows-every-day-from-today-days-without-tasks-too.
  - [x] A year (366 days) from today: a task due later is headed without the days before it, and scrolling adds no days past it _(recommended, built)_
  - [ ] Two years from today
  - [ ] No limit (a task due in 2099 makes tens of thousands of headings)
  - [ ] Other:

## Settled

- A1. E6: the update signing key is handed to the whole bundle build, where every npm package and crate build script runs, and to any branch that can dispatch the workflow → One signing job runs only for tags in the `release` environment, and the owner moves the secrets into that environment and limits it to v* tags (built) (product owner, 2026-12-12) → docs/decisions/2026-12-12-the-release-environment-holds-the-update-key-and-admits-only.md
