---
title: 'Folder case renames in two steps, project index notes keep their name, capture never tags, case-rename recovery never blocks open'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.16, R-3.1.36, R-3.7.14, R-3.7.15, R-3.3.5]
tests: [r_3_10_16_a_folder_renamed_only_in_case_where_storage_folds_case, r_3_10_16_an_interrupted_folder_case_rename_is_repaired_at_open, r_3_10_16_a_folder_case_rename_the_storage_cannot_do_changes_nothing, r_3_10_16_a_project_index_is_never_renamed_to_another_name, capture_never_saves_a_tag, a_saved_capture_reads_back_as_saved, r_3_3_5_a_failed_case_rename_recovery_never_stops_the_vault_opening]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Four review questions, answered "yes on all" (product owner, 2026-11-27), so each takes its
recommended answer:

1. Case-only folder renames on case-folding storage: "Do it in two steps automatically, as file
   case-renames already are. Users on macOS and Windows then get the same result as on Linux, and
   the tree's Rename never fails for a reason they cannot see."
2. Renaming a project's `index.md`: "Refuse a rename or move of a project's index.md to a path that
   is not an index.md, with a message naming the project. Renaming the folder still renames the
   project. This is the conservative choice: it never silently moves tasks out of a project."
3. A second `#word`, or a `#Name` chip turned back into text, in capture: "Escape them on save
   (`\#work`), so capture never makes a tag, as R-3.7.15 and §Q6(a) say."
4. A failed case-rename recovery at open: "Open anyway and keep the error for the caller to
   report, as compaction does: the note stays under its temporary name and the record is kept, so
   nothing is lost and the next open tries again."

## Decision

1. Where the storage folds case (macOS, Windows), a folder renamed only in letter case (`Work` to
   `work`) is renamed by its files, in one step of the vault under the write lock
   (`Vault::rename_folder_case_only`): every file moves out to a temporary name
   (`.vault-tmp-rename-<n>-<name>`) beside the folder, which empties it so the storage drops the
   old spelling, then to its path under the new spelling. `.vault/local/case-rename.json` lists
   every file under a temporary name meanwhile (a list now; a single-file record from before is
   still read), and `open` puts back each one still there. History gets one rename per file once
   all are moved. If a step fails, or the storage still does not list every file under its new
   path (something the listing leaves out, such as a stray temporary file or a `.DS_Store`, keeps
   the folder), every file is moved back and the rename is `invalid`. A note moved into another
   spelling of a folder that still holds other files stays `invalid`, and so does undoing one
   file's rename of a folder case rename while the folder holds others (both marked assumed in
   R-3.10.16: the folder cannot change spelling while files are in it, and renaming the folder
   back does it).
2. `keep_project_keys` refuses (`OpError::ProjectIndex`, `invalid`) a rename or move whose moves
   take a project's `index.md` to a path whose file name is not `index.md`; the message names the
   project's title and key. Folder renames move the index to `<new folder>/index.md` and are
   unaffected.
3. `Capture::to_new_task` escapes every word the saved line would read as a tag (found with the
   format's own parse of that line), as it escapes words that would read as tokens.
4. `Vault::open_without_compaction` no longer fails when the recovery fails: the error is kept
   (`Vault::case_rename_error`) and the CLI, `vaultd` MCP and the desktop app log it as a warning
   beside the compaction warning (E9).

Also fixed on the way (a bug the new tests found): after a case-only rename on folding storage the
session read the old spelling again, which still reads as the file there, so the note was known
under both names; a renamed file's old path is now dropped instead of read again.

Amends docs/decisions/2026-11-27-case-only-renames-a-recorded-temporary-name-and-folder-case-.md:
its refusal of folder case changes on folding storage is replaced by point 1; its file case-rename
and recovery stand.

## Alternatives turned down

- Folder case renames: refusing them with `invalid` (the earlier assumed behaviour), and treating
  them as a no-op that keeps the old spelling: turned down by the answer.
- Folder case renames through two ordinary renames per file via a visible temporary folder: undo
  would then work file by file, but history, the feed and sync would show and push a transient
  folder on every rename (the reason the earlier decision kept temporary names unlisted).
- A new `Fs` folder-rename method: still turned down as in the earlier decision (every `Fs` would
  need it).
- Project index renames: allowing them (the key, title and status are lost), and writing a new
  `index.md` carrying the key first: turned down by the answer.
- Capture tags: saving a later `#word` or a turned-back chip as typed, or escaping only turned-back
  chips: turned down by the answer.
- Recovery failure: failing `Vault::open` (the old behaviour) locks the user out of the whole vault
  over one file.

## Conventions taken during the build

- The `index.md` check compares the file name ignoring ASCII case, as the project resolver does.
  A move of a project's `index.md` to an `index.md` in another folder is allowed, as the answer
  says ("a path that is not an index.md"), even where that folder is no project.
- In a list with a default tag (R-3.10.8), a typed `#tag` equal to that tag is the list's tag where
  it was typed (`Send invoice #errand`, as before), not title text followed by the tag again: the
  tag comes from the list, not from capture (`apply_defaults` in
  crates/vault-core/src/session/capture_save.rs).
