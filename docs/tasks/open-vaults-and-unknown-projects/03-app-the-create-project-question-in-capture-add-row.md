---
title: 'App: the create-project question in capture, add rows, task edits and the editor; the picker''s No project and Create'
proposal: docs/proposals/open-vaults-and-unknown-projects.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell/CaptureDialog.tsx, app/src/shell/CaptureField.tsx, app/src/shell/tasks, app/src/shell/editor, app/src/shell/notes/ProjectFolder.tsx, app/src/i18n/locales] # the paths this task changes; nobody else edits them meanwhile
depends-on: [open-vaults-and-unknown-projects/01, open-vaults-and-unknown-projects/02] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.18, R-3.7.15]   # the docs/SPEC.md section(s)
acceptance: [app/src/shell/tasks] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- One question component, `CreateProjectQuestion`/`CreateProjectDialog` (app/src/shell/notes/ProjectFolder.tsx):
  name (prefilled), folder (Top level first), Cancel, Don't add a project, Create project (focused).
  Used by quick capture, Add task, Add subtask (a typed token only), the row's and the detail
  panel's title edit (`edit_title` after `titleProject`), and the note editor on leaving a line.
- Core: `drop` in a capture with a list project files the task there (owner, 2026-12-26);
  `clear_project` op for the picker's No project; `title_project` bound in Tauri and wasm.
- Convention: Cancel stays beside the two answers, so a touch user can go back to the text.
- Assumption (spec R-3.7.15, marked): No project on a top-level task whose project is its folder
  moves it to the Inbox; a subtask with its parent's project is refused.
- Convention: the picker's Create “text” is offered when no project of the vault (any status) has
  that title; a closed project of that name offers nothing.
