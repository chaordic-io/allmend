---
title: 'Review answers: attachments named as notes, pasting text, nested and unreachable desktop vaults, links after a closed note'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, platform]         # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.10, R-3.6.38, R-3.6.28, R-3.6.33, 06-ux "Attachments", 06-ux "Desktop specifics"]
tests:
  - crates/vault-core/src/session/attach.rs r_3_10_10_refuses_a_file_named_as_a_note_and_writes_nothing
  - crates/vault-core/src/session/attach.rs any_name_gives_a_portable_unique_path
  - crates/vault-mcp/tests/mcp.rs (add_attachment refusals)
  - crates/vault-cli/tests/cli.rs r_3_3_68_attach_copies_the_file_and_links_it
  - app/src/shell/editor/attachments.test.tsx (pastes the text…; refuses a file named as a note…; appends the links…; says the files are unlinked…)
  - app/src-tauri/src/core.rs r_3_6_28_nested_vaults_are_found_within_the_bound, r_3_6_28_links_are_not_followed
  - app/src-tauri/tests/core_bridge.rs r_3_6_28_a_folder_around_a_closed_vault_is_refused
  - app/src-tauri/tests/core_bridge.rs r_3_6_33_mounted_folders_are_remembered_and_reopened
  - app/src/shell/Shell.test.tsx "R-3.6.33: a remembered vault that can't be reached"
  - app/src/core/wasm.test.ts, app/src/core/tauri.test.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Five open review questions, answered by the product owner on 2026-11-27: "as recommended."
(product owner, 2026-11-27). Each takes the recommended option:

1. "Adding a file named `*.md` writes a note through the attachment path, and the session does not
   index it" (vault-core session `attach.rs`). Recommended: "Refuse it (`invalid`, field
   `file_name`)."
2. "Pasting from Word, Excel or a browser that also puts an image on the clipboard attaches a
   picture instead of pasting the text" (`NoteEditor.tsx`). Recommended: "Paste the text when the
   clipboard has text/plain alongside the files, and attach only when it carries files and no text."
3. "A plain folder holding a vault that isn't open becomes a vault around it" (`core.rs`).
   Recommended: "Refuse (invalid) when any `.vault/` exists below the folder, found by a bounded
   walk."
4. "A remembered vault on a drive that isn't mounted at start is forgotten for good" (`core.rs`).
   Recommended: "Keep it remembered but not opened (shown as unavailable), dropping it only when the
   user closes it."
5. "New assumed behaviour: files added after their note closed stay unlinked, with a toast"
   (SPEC R-3.6.38). Recommended: "append the links to the end of the note through the core when the
   editor is gone, so the files are not left unlinked."

## Decision

1. `add_attachment` (and so MCP `add_attachment`, `vault attach` and the app) refuses a file whose
   name, as given or as made portable, ends in `.md` in any letter case: `invalid`, field
   `file_name`, "notes are added as notes", before anything is written (R-3.10.10). An attachment
   is never a note (R-3.1.59). The app says "<name> is a note, so it can't be attached."
2. A paste whose clipboard has non-empty `text/plain` pastes the text, as any paste does, even when
   it carries files too; only a clipboard with files and no text (a screenshot, a file copied in the
   file manager) is attached (R-3.6.38).
3. Opening a plain folder (one in no vault) is refused with `invalid` when a vault is below it: an
   open one, or any folder with a `.vault/` found by a breadth-first walk of at most 8 folder levels
   and 20,000 entries read, not following symbolic links, not looking into `.vault/`, passing over
   folders it can't read (R-3.6.28). When the walk reaches its bound without finding one, the folder
   becomes a vault: *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*, the conservative reading of a walk that is
   bounded so a home folder doesn't stall the open.
4. A remembered folder whose `.vault/` can't be seen at start (unplugged drive, share not
   connected, folder deleted or no longer a vault), or that fails to open, stays in `mounts.json`
   and is listed as unavailable: in Settings with its folder name, "Can't be reached: <path>", "Try
   again" and "Close"; in the sidebar as "<n> vault(s) can't be reached", linking to Settings. "Try
   again" opens it once its `.vault/` is visible (never initialising it) and otherwise says "<path>
   still can't be reached."; "Close" forgets it. Nothing else drops it (R-3.6.33). Shell commands
   `core_unavailable_vaults`, `core_retry_vault`, `core_forget_vault`; the web has none unavailable.
5. When the note was closed before the core finished adding its files, the app appends their links
   to the end of the note through the core (`append_to_note` op, one per line) and says "“<title>”
   was closed before the link(s) to <names> could go in, so it's/they're at the end of the note
   now." Only if that append fails does the earlier "… is/are in the vault now, but … was closed
   before its/their links could go in" toast show (R-3.6.38).

## Alternatives turned down

- (1) Writing it under its own name as a note with arbitrary bytes (the old behaviour: an unindexed
  note); renaming it so it stays an attachment (`Plan.md.txt`); importing it as a note.
- (2) Attaching any clipboard with files and dropping its text (the old behaviour); pasting the text
  and offering "Attach as image instead" in a toast.
- (3) Refusing only when an open vault is inside (the old assumed behaviour); initialising and
  excluding nested vault folders from the outer vault's index.
- (4) Dropping it and rewriting `mounts.json` (the old behaviour); keeping it for N starts.
- (5) Leaving the files unlinked with a toast (the old assumed behaviour); cancelling the adds not
  yet started when the note closes.

## Conventions taken during the build

- The walk's bound (8 levels, 20,000 entries) and its rules (no symbolic links, unreadable folders
  passed over) are an agent's choice; the open-vault check runs too, so an open vault deeper than
  the bound still refuses.
- Unavailable folders are saved after the open ones in `mounts.json`, so the order changes after a
  start with one unreachable; a retry that fails for another reason than reachability shows the
  error in Settings as other open failures do.
