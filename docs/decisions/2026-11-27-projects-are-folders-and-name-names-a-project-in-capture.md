---
title: 'Projects are folders, and #Name names a project in capture'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.3", "3.7", "3.10"]
tests:
  - "crates/vault-core/src/project/mod.rs: r_3_1_36_projects_are_folders_with_an_escape_hatch_and_nesting"
  - "crates/vault-core/src/project/mod.rs: r_3_1_38_generated_keys_come_from_folder_names"
  - "crates/vault-core/src/lint/tests.rs: r_3_1_36_single_note_projects_and_notes_outside_projects_are_reported"
  - "crates/vault-core/src/session/tests/lists.rs: r_3_1_56_fix_moves_single_note_projects_into_folders"
  - "crates/vault-core/src/session/tests/lists.rs: r_3_10_20_a_project_page_lists_index_md_first"
  - "crates/vault-core/src/capture/tests.rs: the `#Name` project chip tests"
  - "app/src-tauri/tests/core_bridge.rs: status_choice_folders_projects_and_capture_defaults_cross_the_bridge"
superseded-by: docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md  # its projects/ folder part; the rest stands
---

## Trigger

"Currently any and all tasks I add turn up in inbox, even if I add it to today, or as #today. How do
I assign them to boxes?" … "I'm also not sure about projects as a construct, it overlaps with
folders. But perhaps we should be able to mark folders as project folders, and derive projects
thusly?" … "we should be able to create a new project with a task, by adding #<project-name>, if
the name does not match an existing project, create a new one, otherwise, add it to the project in
question." (product owner, 2026-11-27, trying the first local build). The proposal
docs/proposals/projects-tasks-notes-ux.md answered with §3 and the questions §Q1 to §Q7; "agree to
all." (product owner, 2026-11-27), then "Can we make sure that we prioritize the project index.md
first when ordering?" (product owner, 2026-11-27).

## Decision

- **Projects are folders** (SPEC R-3.1.36): every direct subfolder of the projects folder
  (`projects` in `config.toml`, default `projects`, R-3.3.4) that holds a note is a project, with or
  without an `index.md`; any other folder whose `index.md` has `type: project` is one too (§Q2).
  Folders inside a project are plain folders (§Q3) unless their own `index.md` says `type: project`
  (a sub-project, as before). The title is `title:` in `index.md`, else the folder's name; the key is
  `key:` there, else generated from the folder's name (R-3.1.38).
- **Single-note projects are no longer projects** (§Q1): lint reports `single-note-project`, and
  `lint --fix` moves each to `projects/<Name>/index.md` with links rewritten, writing the key it had
  so `@project` tokens keep resolving (R-3.1.54 to R-3.1.56). Notes directly in `projects/` are in no
  project and get the hint `note-outside-project` (§Q4).
- **A project page lists its `index.md`'s tasks first**, then the other notes' in path order
  (R-3.10.20).
- **`#Name` and `#"Quoted name"` in capture name a project** (§Q6, R-3.7.15): matched by title,
  folder name or key ignoring case and accents; an unknown name is shown as new and created on save
  (§Q7); tags are no longer typed in capture; `\#x` stays text. A project's new tasks go into its
  `index.md`, created when needed, under `tasks_heading` when set, else at the end (§Q5, R-3.1.43,
  R-3.10.8). `vault project new` and `create_project` make the folder (R-3.3.58).
- Capture saves take the list's defaults (due, project, tag, priority); what was typed wins
  (R-3.10.8, R-3.10.19).

## Alternatives turned down

- Keep both kinds of project (single note and folder): two constructs overlapping with folders,
  which is what the product owner pointed out.
- A hidden `.project` marker file: people and agents miss it, and some sync tools skip dot-files.
- Every folder is a project: `daily/`, `views/` and `attachments/` would become projects.
- `+project` or `>project` for projects in capture, keeping `#` for tags (§Q6 b, c): the product
  owner asked for `#`, and Todoist users expect it.
- Creating an unknown `#Name` silently, or asking in a dialog (§Q7 b, c): a typo would become a
  project unseen, or every new project would cost a dialog.
- Each subfolder of a project a sub-project (§Q3 b), each note directly in `projects/` a project
  (§Q4 b), new project tasks in a `Tasks.md` or wherever the page is (§Q5 b, c).

## Conventions taken during the build

- The project title follows the proposal literally: `title:` in `index.md`, else the folder name;
  an `index.md`'s `# heading` does not name the project (the note's own title stays its heading).
- `lint --fix` moves a single-note project only when no note already lives in the target folder
  (letter case ignored); `Name` is the file name, or the title for an `index.md`.
- The index cache version went to 2 (the per-file records gained the frontmatter `title`).
- The e2e vault's `projects/Website relaunch.md` moved to `projects/Website relaunch/index.md`.
- For the status choice the query language gained `sort: completed` and `group: done` (R-3.2.25),
  so the merge of several vaults' lists keeps the completion order with the existing machinery.
