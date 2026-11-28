---
title: 'Projects are folders marked in their index.md, with no special projects folder'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.3", "3.6", "3.7", "3.10"]
tests: [crates/vault-core/src/project/mod.rs, crates/vault-core/src/ops/project.rs, crates/vault-core/src/session/tests/projects.rs, crates/vault-core/src/lint/tests.rs, crates/vault-cli/tests/cli.rs, crates/vault-wasm/js/test/wasm.test.ts, app/src/shell/notes/NotesTree.test.tsx, app/src/shell/CaptureDialog.test.tsx, app/src/shell/tasks/TaskEditing.test.tsx, app/src/test/e2e/vault.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

While designing procedures (docs/proposals/procedures.md), the product owner asked "I thought our
projects are only live in the projects folder?" and, told of the escape hatch (a folder anywhere
whose `index.md` has `type: project`), said: "If this is the case, I'd probably remove the special
projects folder, and instead rely on front matter, but being able to right-click any folder that is
not a project, mark it a project, and auto-create the index.md." (2026-11-28)

## Decision

Replaces the "projects/ folder" part of
docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md; its other
parts (a project is a folder, `#Name` names a project in capture, sub-projects, folders inside a
project are plain folders) stand.

- **A project is a folder whose `index.md` has `type: project`**, wherever it is. No folder is
  special: the `projects` setting in config.toml goes, and a folder in `projects/` without the
  marker is a plain folder.
- **Mark as project:** right-clicking (or "…" on) any folder that is not a project offers "Mark as
  project", which writes `type: project` into its `index.md`, creating the `index.md` when it is
  missing. A project folder offers "Unmark as project", which removes that line and keeps the note.
- **New projects** ("+ New project", the "New project" chip of an unknown `#Name` in capture) ask
  for the folder to make the project in, with the vault's root selected; the user can pick another.
- **No migration:** there is no production use yet (product owner: "No migration, we have no
  production use yet. Just make it work like this from now."). The demo vaults and tests are
  changed to mark their projects.
- **Procedures follow the same model** (product owner, same day): any note marked `type: procedure`
  by "Mark as procedure"; docs/proposals/procedures.md §Q0 answered (a).
- **When:** built next, after Round 2 is verified and before search step 1.

## Alternatives turned down

- Keep `projects/` with marked folders elsewhere as an escape hatch (the rule until now): two ways
  to be a project; the product owner prefers one, set in the files.
- A one-time migration writing the marker into every folder in `projects/`: not needed without
  production use.
- Keep `projects/` as legacy beside marked folders: two rules forever.
- New projects always in a default folder, or always at the root without asking: the product owner
  chose to ask, with the root suggested.

## Conventions taken during the build

- Core ops `mark_project { folder }` / `unmark_project { folder }` (SPEC R-3.10.22); CLI
  `mimirbase project mark|unmark <folder>` and `mimirbase project new <name> --in <folder>` (default
  the vault's root). No MCP tool: MCP has no project tools today, and agents can write the
  frontmatter line directly.
- Assumed, to confirm (SPEC markers dated 2026-11-28): marking an `index.md` whose `type:` names
  something else is refused, not replaced; `lint --fix` moves a single-note project to
  `<Name>/index.md` beside it; capture asks for a new project's folder on save, root selected.
