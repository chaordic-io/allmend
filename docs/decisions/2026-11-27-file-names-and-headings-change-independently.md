---
title: File names and headings change independently
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.41, R-3.6.42, R-3.10.16] # the docs/SPEC.md section(s)
tests: [session::tests::files::r_3_6_42_rename_changes_only_the_file_name, app NotesTree.test.tsx (file names, Rename, filter)] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-27, on Rename rewriting a note's heading: "we just set the header the
first time on creation, but after that, filename and header can change independently … I think we
do the simple thing."

## Decision

- Creating a note still writes its name as the first heading (`# Name`, R-3.10.15).
- After that the file name and the heading are independent. Rename (`rename_note_as`, the notes
  tree's Rename) changes only the file name, with links rewritten as before (R-3.1.49); it never
  rewrites the heading (R-3.6.42). Editing the heading never renames the file.
- The notes tree shows each note by its file name without `.md`, sorted by it, and its filter
  matches that name (R-3.6.41); Rename offers that name. A folder's `index.md`, a project's
  among them, shows as "index".
- Titles (R-3.1.7: the first heading, else the file name) stay everywhere else: the editor's
  heading, search, link suggestions, backlinks, Recent, the window title.
- This supersedes the heading rewrite of
  docs/decisions/2026-11-27-renames-keep-project-keys-and-note-titles-new-projects-write.md
  (`ops::retitle_note` is removed, and the tree's prefill with the shown title). Its project-key
  part (keys written before a rename or move, `key:` for a taken folder key) stays in force.

## Alternatives turned down

- Keep rewriting the heading when it equals the old title (the superseded decision): the two
  names stay coupled in a way that depends on how the heading is written; the product owner chose
  the simple rule.
- Keep showing titles in the tree while Rename changes only the file name: the rename looks like it
  did nothing (the reason the superseded decision coupled them).
- Rename the file when the heading changes: a file name changing under the user and under agents'
  links on every heading edit.

## Conventions taken during the build

- `listFolders` still returns each note's title (other callers use it); only the order changed,
  to the file name, folded as before.
