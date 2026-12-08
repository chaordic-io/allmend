---
title: 'New folder makes an empty folder, numeric dates follow the date format, project folders in the notes tree'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [notes, capture]       # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.1, R-3.3.5, R-3.3.70, R-3.6.41, R-3.7.4, R-3.7.12, R-3.10.14, R-3.10.15, R-3.10.17, R-3.12.1, R-3.12.3]
tests: [crates/vault-core/tests/vaultio/fs_contract.rs, crates/vault-core/src/session/tests/files.rs, crates/vault-core/src/capture/tests.rs, crates/vault-wasm/src/tests.rs, crates/vault-wasm/js/test/storage.test.ts, crates/vault-wasm/js/test/wasm.test.ts, crates/vault-cli/tests/cli.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Two recommendations put to the product owner while the notes navigation tab and Settings → Date
format were built, and accepted on 2026-11-27: "Accept all three recommendations." (1) "New
folder" should create a real, empty folder instead of the assumed `index.md` (R-3.10.15 carried
that as *assumed 2026-11-27, confirmed by the owner 2026-12-08*); (2) numeric dates typed in quick capture should
follow the user's date format, not only the locale's grammar. A further request the same day:
"Project folders should be first class notes in our new notes navigation tab."

## Decision

- `create_folder` makes a real, empty folder with no file in it. The storage interface (R-3.3.1)
  makes an empty folder, removes one that holds nothing, and lists the empty folders (those
  holding no file at any depth, outside `.vault/local/`), on the native folder, in memory, in the
  web client's mirror and in both browser storage adapters. `list_folders` shows empty folders.
  No file is written, so there is no history change and nothing to undo; `created` is the
  folder. A folder that exists, holding a file or empty, any letter case, is `conflict`. It
  syncs once it holds a file: sync stores files. The server's store keeps files only and refuses
  an empty folder (`invalid`). Projects keep their `index.md`.
- Which folders are removed: a rename, removal or swap that takes the last file out of a folder
  removes it and every parent it leaves empty (R-3.3.5, kept for folders the vault empties), on
  every storage; nothing else does, so a folder made empty stays until it is deleted or holds a
  file that then leaves. `delete_folder` removes the folder with its files and empty folders and
  keeps the folder that held it (deleting a subfolder never takes its parent away);
  `rename_folder` moves its empty folders too. Empty folders have no history: undoing a delete or
  rename restores the files only.
- Capture preview and save take an optional `date_order`: `"dmy" | "mdy" | "ymd" | null`
  (`CaptureRequest.date_order`; the desktop command's and the web binding's `dateOrder`); null or
  absent is the locale's grammar as before. With an order, the grammar's numeric date order is
  replaced and `/`, `.`, `-` all separate the parts (data on the one parser,
  `Grammar::with_date_order`, never a branch per locale). Without a year `ymd` reads month then
  day; `.` needs a closing dot (`3.4.`) and `-` needs the year, so numbers (`3.4`) and ranges
  (`10-12`) stay text. ISO dates read as such in every order. MCP's `capture` keeps the locale's.
- `list_folders` without a root shows the projects folder and its project folders, with their
  notes; it still leaves out hidden folders, `views/` and the attachments folder. The app marks
  project folders by `ProjectSummary.folder`.

## Alternatives turned down

- An `index.md` in every new folder (the earlier assumption): a file the user did not ask for,
  which shows up as a note.
- A hidden marker file (`.keep`) so an empty folder syncs: a file nobody asked for, in every
  client and in the vault's history; the folder appears on other devices once it holds a note.
- Removing every empty folder the vault finds (pruning on open or listing): it would remove the
  folder the user just made.
- `delete_folder` removing parents it leaves empty, as the storage does for files: deleting a
  subfolder would make its parent disappear from the tree.
- A branch per locale or per setting in the parser for the date order: forbidden (E4); the order
  and separators are grammar data.
- Accepting `.` and `-` without a year (`3.4`, `10-12`): reads numbers and page ranges as dates.

## Conventions taken during the build

- A refresh in the web client reports `folders_changed` (client: `foldersChanged`) when empty
  folders were made or removed outside the tab, so the tree can be listed again.
- The browser storage's `removeFolder` leaves a folder that holds anything, and `createFolder`
  keeps one that exists, so a flush never blocks on another tab's folder.
- Creating a folder where the storage folds case and another spelling of its parent holds files is
  refused as moving a note there is (R-3.10.16).
