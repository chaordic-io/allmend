---
title: 'Template tasks are left out of the index''s derived tables and bookmarks are addressed by line'
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [notes]                # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.75, R-3.1.76, R-3.3.99, R-3.10.39, R-3.10.38, R-3.3.98]
tests:
  - crates/vault-core/src/index/tests.rs (r_3_1_75_a_templates_tasks_leave_every_list_and_come_back_when_the_folder_changes)
  - crates/vault-core/src/lint/tests.rs (r_3_1_75_templates_are_not_linted_as_tasks)
  - crates/vault-core/src/format/template.rs (tests)
  - crates/vault-core/src/ops/bookmarks.rs (tests)
  - crates/vault-core/src/session/tests/templates.rs
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The notes round's steps 4 and 5 (docs/proposals/notes-round.md §3.1, §3.5, built on the §Q
recommended answers): template notes whose tasks are no tasks (§Q2), and bookmarks kept as a note
of links (§Q13). Both needed a technical shape the proposal left open.

## Decision

- **Where template tasks drop out:** the index keeps every file's records as parsed (they do not
  depend on any setting, so the cache stays valid, R-3.2.27), and leaves a template's tasks out of
  its derived tables (ids, blockers, task trees, task search terms) and out of `Index::tasks` and
  `tasks_in_note`, which every task list, query and the agenda go through. The templates folder is
  an `IndexConfig` field; a changed `templates` setting rebuilds the derived tables from the
  records, parsing nothing again. Ranked search drops a template's task documents; `allmend lint`
  checks a copy of the note set whose template notes have no tasks, and drops broken-link
  diagnostics for links with `{{` in a template.
- **Template expansion is pure text work in `vault_core::format::template`**, run on the
  template's text: ids are stripped by the spans of the core's own parse (the frontmatter `id:` by a
  line scan of the YAML, since a template's frontmatter may hold `{{…}}`, which YAML may refuse),
  variables after that, the title last, so a name with braces is never expanded.
- **Bookmarks are addressed by their line** (1-based) in `unbookmark` and `move_bookmark`, as
  `bookmarks()` gives it; the op re-reads the note inside its compare-and-swap retry and refuses a
  line that is no bookmark any more (`invalid`), so a stale line never removes the wrong text.
  Each op is one edit of one line (two for a move); the note is made only by the first bookmark.
- **Files are bookmarked through `link_for`**, which gains `LinkTo::File { path }` writing
  `[[path]]`, checked to resolve back as every link it writes.
- **`set_daily_template` is an op** that edits one key of `config.toml` with `toml_edit`
  (`vault::edit_key`, the same compare-and-swap loop as `edit_agent`, now shared), so the app needs
  no new binding.

## Alternatives turned down

- **Dropping a template's tasks from its `FileEntry` records:** the records would depend on the
  templates setting, so the cache would need its own version check on it and a setting change
  would re-parse every template.
- **Filtering template tasks in each consumer (queries, agenda, lint, chips):** many places, easy to
  miss one; the index's two task iterators and its derived tables cover them all.
- **Addressing a bookmark by its link text:** two items may hold the same link, and the text
  changes on renames; the line is what the minimal write needs anyway.
- **A separate `set_config_key` binding for the app:** another bridge function in Tauri, WASM and
  the fakes for one key.

## Conventions taken during the build

- `{{date+Nd}}` takes at most six digits; a date out of range keeps the placeholder as written.
- A daily template that names no note is passed over (the date heading is written).
- "Add tasks from template" gives the copies no `@id`s (a template copy drops them; ids come when
  something needs one).
- `{{title}}` in "Add tasks from template" is the title of the note the tasks go into.
