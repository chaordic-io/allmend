---
title: 'Case-only renames: a recorded temporary name, and folder case changes refused where storage folds case'
date: 2026-11-27
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.5, R-3.10.16]   # the docs/SPEC.md section(s)
tests: [r_3_3_5_a_case_only_rename_stopped_half_way_is_put_back_at_open, r_3_3_5_a_folder_the_vault_empties_is_removed, r_3_10_16_a_case_only_rename_works_where_the_filesystem_folds_case]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Two review findings (behaviour lens) on the case-only rename added for R-3.1.3: on macOS and
Windows, renaming folder `Work` to `work` renamed each file through a temporary name but left the
folder spelt `Work` while reporting success; and a case-only note rename that stopped between its
two steps left the note under a hidden `.vault-tmp-rename-*` name nothing recovered (E13).

## Decision

- A case-only file rename keeps its two steps through `.vault-tmp-rename-<name>` in the same
  folder, and while the file has that name `.vault/local/case-rename.json` records where it was
  and its temporary name. `Vault::open` reads the record under the write lock and puts a
  temporary file still there back under its old name (which history still has), or beside it as
  `<stem> 2.<ext>`, … when another file took the name; then drops the record.
- A rename that changes only the letter case of a folder (the whole path differs only in case and
  the parents differ) is `invalid` where the storage folds case, detected as `to` reading as a file
  while no file is listed under that spelling. Nothing is written. Renaming through another name
  works, since `NativeFs` now removes a folder (outside `.vault/`) that a rename or delete
  empties. Marked as assumed in the spec, as it is user-visible.

## Alternatives turned down

- Renaming the folder itself through a new `Fs` folder-rename method: every `Fs` (MemoryFs,
  NativeFs, the server's StoreFs, the web MirrorFs, test stores) would need it, history records one
  rename per file with its own compare-and-swap, and undoing one of those records on folding
  storage meets the same problem again. Larger and harder to make safe than refusing.
- Leaving the temporary file listed (a visible intermediate name): the watcher and sync would
  record and push a transient file on every case-only rename.
- Scanning for `.vault-tmp-rename-*` files at open: listings skip temporary files, so this needs a
  new listing on every `Fs`; the record in `.vault/local/` uses only existing operations.

## Amendment

- Amendment (review question, answered "yes on all" (product owner, 2026-11-27)): a folder renamed
  only in letter case on storage that folds case is no longer refused; its files are moved out to
  temporary names and back under the new spelling, recorded for recovery at open
  (docs/decisions/2026-11-27-folder-case-renames-in-two-steps-project-index-notes-keep-th.md, R-3.10.16).
  The file case-rename and its recovery above stand.
