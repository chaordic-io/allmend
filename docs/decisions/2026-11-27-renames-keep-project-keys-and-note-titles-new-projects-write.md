---
title: 'Renames keep project keys and note titles, new projects write a taken key'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.38, R-3.10.16, R-3.6.42, R-3.3.58] # the docs/SPEC.md section(s)
tests: [session::tests::files::r_3_10_16_renaming_a_project_folder_keeps_its_key, session::tests::files::r_3_10_16_moving_a_project_index_keeps_its_key, ops::project::tests::r_3_3_58_a_taken_folder_key_is_written] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Three review questions (2026-11-27), each answered "as recommended." (product owner, 2026-11-27):

1. vault-core-session: renaming a project's folder (`rename_folder`, or `rename_note` on its
   `index.md`) changed its generated key, so `@project(old)` tokens stopped resolving. Recommended:
   "Write the generated key into index.md first, as fix_project_notes already does, so a rename
   never changes which tasks belong to a project."
2. app-ui: Rename in the notes tree changed only the file name, so the tree, editor and search still
   showed the old title and the rename looked like it did nothing; the dialog was prefilled with the
   file stem. Recommended: "Rename the file and, when the first `# ` heading equals the old title,
   rewrite it too, in one core op. The tree then shows what the user typed. Prefill the dialog with
   the shown title."
3. vault-core-format: `vault project new "Website relaunch"` next to an existing
   `projects/website-relaunch/` reported `website-relaunch-2`, but with no `key:` written, path-order
   numbering gave the new project `website-relaunch` and moved every existing
   `@project(website-relaunch)` task to it. Recommended: "write `key:` only when the folder-derived
   key is taken. This keeps index.md minimal in the common case, guarantees the reported key, and
   never moves existing tasks to another project."

## Decision

- A rename or move of notes or folders (`rename_note`, `move_note`, `rename_folder` and the tree's
  `_as` forms) first writes the generated key of every project whose key the move would change
  (its own folder renamed, or another project's numbering shifted) into its `index.md`, creating
  that note when the folder has none, then moves the files (R-3.10.16, R-3.1.38). One core function,
  `ops::keep_project_keys`, decides which, by resolving the projects as they would be after the move.
- *Superseded on 2026-11-27 by
  docs/decisions/2026-11-27-file-names-and-headings-change-independently.md: Rename changes only
  the file name, and the tree shows file names. The rest of this decision stays in force.*
  `rename_note_as` (the tree's Rename) renames the file and, when the note's first `# ` heading is
  its title written as plain text, rewrites that heading's text to the typed name, in the same op
  and the same undo set (`ops::retitle_note`). A heading with markup, or a note titled by its file
  name, keeps its text. The dialog is prefilled with the shown title (R-3.6.42).
- `create_project` writes `key:` into the new `index.md` when a key is given or when the key the
  folder's name gives is taken already (`free_key(stem) != key_from_title(stem)`), so the reported
  key is the project's and nothing is renumbered (R-3.3.58).

## Alternatives turned down

- Keep the folder rename as it was (the key changes silently): tasks drop out of their project.
- Refuse renaming a project folder through the tree's ops, leaving it to a dedicated project rename:
  a second path for one action, and the tree's folder rename would fail for no visible reason.
- Rename only the file (the shown title stays the heading): the rename looks like it did nothing.
- Make Rename change the heading and let the core rename the file after it: the same result for
  notes with a heading, but no rename at all for notes titled by their file name.
- Never write `key:` without `--key`: existing generated keys get renumbered and the printed key can
  belong to the other project.
- Refuse a name whose folder key is taken unless `--key` is given: a needless error for a name that
  works.

## Conventions taken during the build

- The key is written only for projects whose key would change, not for every project in a moved
  folder, so a move writes as few files as it can (minimal writes).
- A blank typed name, or one equal to the title, leaves the heading as it is.
