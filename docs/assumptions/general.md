# Assumptions: questions no proposal owns

Questions about code no proposal's task changed (found by the review loop).

<!-- Questions the spec didn't settle while the code they concern was built. Each was built on the recommended option
(ticked), unless it is marked blocking. To answer, tick the question: with the ticked option unchanged it
confirms what was built; tick another option instead (and untick the built one), or "Other:" with a few
words, to have it changed. Agents process answered questions into decisions and move them to Settled.
Reference: /discipline:working, "Deciding, assuming, asking". -->

## Open

- [ ] **A10. A bare `@project` flag becomes an unknown project with an empty name, so the save asks "Create project “”?" and Create can never succeed** — built (crates/vault-core/src/capture/mod.rs:1523)
  Review (behaviour): `typed.first("project")` turns a valueless `@project` into `CaptureProject { name: "", token: true }` (the test `format_token_keys_are_never_assignees` now expects `project=`). `resolve_project` never finds key "". The save with no answer is refused with "`@project()` names no project", and the app's dialog offers to create a project named "". With Create and no name typed, `plan_project` refuses an empty name (ops/project.rs:65). With a name typed, `new_project` sets key `Some("")`, and what an empty key does is undefined. Only Drop works. The proposal (§Q3, §Q8, Built conventions) covers `@project(x)` and several tokens, but not a flag with no value.
  - [x] Option 2: only a `@project` token with a non-empty value sets `c.project`. A bare flag stays text, escaped as other unwritable tokens are, so nothing is lost and no dialog asks about a nameless project. _(recommended, built)_
  - [ ] Current: a bare `@project` is an unknown project named "", and the user must answer the dialog (only Drop works)
  - [ ] A bare `@project` names no project and stays title text, escaped on save, like a refused token
  - [ ] A bare `@project` names no project and is silently left off the saved line
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/capture/mod.rs", "lens": "behaviour", "title": "A bare `@project` flag becomes an unknown project with an empty name, so the save asks \"Create project \u201c\u201d?\" and Create can never succeed", "unit": "vault-core-capture"} -->

## Settled

- A1. E6: the update signing key is handed to the whole bundle build, where every npm package and crate build script runs, and to any branch that can dispatch the workflow → One signing job runs only for tags in the `release` environment, and the owner moves the secrets into that environment and limits it to v* tags (built) (product owner, 2026-12-12) → docs/decisions/2026-12-12-the-release-environment-holds-the-update-key-and-admits-only.md
- A2. When a file is copied into the vault but can't be listed on its task, what is the user told? → The toast says the file couldn't be attached, with the reason ("Couldn't attach plan.pdf. …"), as for any refusal; the copy stays, and `allmend lint` lists it as an unused attachment. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A3. E9: if attaching fails after the task is captured, the row shows an error as if the task was not added, and the picked files are dropped → One toast: 'Task added, but these couldn't be attached to it: <names>. <reason>', where the names are the note titles and 'New note' (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A4. The attached card's × is hidden on touch devices but can still be tapped, so tapping a card's corner removes the attachment → Always show the × where there is no hover, at its current size (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A5. Asking to edit another task while the edit box holds unsaved changes → The focus goes back to the open box, which stays; nothing is lost or written (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A6. What Settings → Updates says when the running build is not a tagged release → Show the version and say it is a development build: "You have version 0.1.3, a development build, not a release." (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A7. Should a build that isn't a tagged release show its version the same way as a release? → Option 3: the shell's app_info reports whether the build came from a version tag (set by release.yml's tag run) and the UI adds a short, localised "development build" marker when it didn't. A tagged release reads exactly as it does now, and an untagged build is never mistaken for the release. Record the answer in R-3.6.168. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A8. R-3.6.168 still says Settings → Updates always shows "You have version …"; the new development-build line and the `released` flag are not in the spec, not even as an assumption → Show the version and say it is a development build: "You have version 0.1.3, a development build, not a release." (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A9. How far ahead should Upcoming's days without tasks reach? → A year (366 days) from today: a task due later is headed without the days before it, and scrolling adds no days past it (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
