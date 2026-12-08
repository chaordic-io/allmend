---
title: 'Attachments in the core: one configurable folder, the file''s own name, full-path embeds, files resolved after notes'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.3", "3.10"] # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/session/attach.rs", "crates/vault-core/src/paths/portable.rs", "crates/vault-core/src/ops/tests.rs: r_3_1_59_renaming_an_attachment_rewrites_every_link_form", "crates/vault-core/src/lint/tests.rs: r_3_1_59_unused_attachments_are_information_only", "crates/vault-core/src/vault/config.rs: r_3_1_59_the_attachments_folder_is_configurable", "crates/vault-core/tests/syncclient/e2e.rs: r_3_10_10_a_20_mib_attachment_syncs_unchanged_and_a_larger_one_never_leaves", "crates/vault-mcp/tests/mcp.rs: r_3_3_49_attachments_are_added_and_listed_without_bytes", "crates/vault-cli/tests/cli.rs: r_3_3_68_attach_copies_the_file_and_links_it", "app/src-tauri/tests/core_bridge.rs: r_3_10_10_attachments_cross_the_bridge_as_raw_bytes", "app/src-tauri/src/attach.rs", "crates/vault-wasm/js/test/wasm.test.ts"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner asked "Do our notes and tasks support file attachments, including embedded images
and pdf previews?" (2026-11-27) and accepted the proposal docs/proposals/attachments.md: "I have
responded to all the open questions, all recommended here too." (2026-11-27). Every §Q took its
recommended answer (§Q-a). This decision records the core's half: the format, the session API, the
bridges, the CLI and MCP (steps 1, 5, 6 and 7); the app's half is
docs/decisions/2026-11-27-attachments-in-the-app-inline-images-pdf-previews-with-pdf-j.md.

## Decision

- One folder for added files, `attachments` unless `.vault/config.toml` sets `attachments` (§Q1 a,
  R-3.1.59, R-3.3.4).
- An added file keeps its own name, made portable (R-3.1.1), with ` 2`, ` 3`, … before the extension
  when the name is taken, letter case ignored; a file in the folder with exactly the same bytes is
  reused instead of copied (§Q2 a, R-3.1.59).
- The link inserted is the embed of the full path, `![[attachments/receipt.pdf]]` (§Q3 a). The core
  returns it and never edits the note itself on an add from the app: the editor inserts it as an
  ordinary edit. The CLI and MCP append it to the note they name (R-3.3.49, R-3.3.68).
- A link resolves to a file that is not a note when no note matches it, through the one resolver:
  by path, then (no `/`) by file name with its extension, never by stem or title (R-3.1.59).
- 32 MiB per added file, the sync server's default blob limit, refused when the file is added
  (`invalid`, field `bytes`); MCP takes at most 5 MiB of base64 content; no quota (§Q7 a, §Q10 a).
- No new task syntax: a task's attachments are the files linked from its line and subtree (§Q6 a,
  R-3.10.12).
- Files outlive notes; `vault lint` reports `unused-attachment` (information only) for files in the
  folder nothing links to; renaming a file rewrites every link to it, all link forms (§Q8 a,
  R-3.1.59).
- Every file syncs everywhere as before (§Q9 a): no protocol change; a 20 MiB file is tested end to
  end through a real `vaultd`.
- MCP and the CLI add and list attachments; MCP never returns file bytes (§Q10 a).

## Alternatives turned down

- Attachments as base64 inside the markdown: unreadable, huge diffs, breaks minimal writes (§4).
- A separate attachment store outside the vault files: breaks "the markdown files are the source of
  truth" (§4).
- A folder next to each note, or a folder per note (§Q1 b, c).
- Always a generated name, or asking each time (§Q2 b, c).
- The file name only, `![[receipt.pdf]]`, or a markdown link (§Q3 b, c): a name can become ambiguous.
- A new `@attach(path)` task token (§Q6 b).
- Another per-file limit, or a per-vault quota now (§Q7 b, c).
- Deleting a note's unused attachments with it; never rewriting links on a rename (§Q8 b, c).
- Downloading attachments only when opened on web and mobile (§Q9 b, step 8): not chosen.
- MCP returning images to agents; no new tools at all (§Q10 b, c).
- Resolving a file by its stem (`[[receipt]]` → `receipt.pdf`), as notes are: a wiki target without
  an extension keeps naming a note.

## Tried and abandoned

- Keeping a pasted file's name with only R-3.1.1's characters replaced: a name such as `_a_ b.png`
  made a link the parser reads as emphasis, not as a link to the file (the property test found it).
  Such names now get the plain form, every ASCII punctuation character but `-` and `.` turned into `-`.

## Conventions taken during the build

- Names also lose `#`, `[`, `]`, `^` and backticks (they would break the wiki link), and white
  space at both ends (a wiki target is trimmed, so `\u{a0}x.png` would not name its file); a Windows device name gets a `_` (`CON.txt` → `CON_.txt`); a name with nothing left is
  `attachment` (assumed 2026-11-27, confirmed by the owner 2026-12-08).
- Reuse compares the bytes themselves, not only the SHA-256, and only files under the attachments
  folder; a size that differs rules a file out without reading it.
- `LinkTarget` gained `{ file: path }`, and the core's error JSON an optional `field`.
- The desktop opener is the `open` crate (MIT, the crate tauri-plugin-opener wraps), not the plugin:
  the plugin would add 34 crates to the app (zbus and an async runtime) for features the app does not
  use, and its JavaScript commands are never needed. `core_open_file` refuses notes, `.vault/`, paths
  that leave the vault (symlinks resolved) and programs and scripts (`exe`, `bat`, `sh`, `js`,
  `desktop`, `lnk`, … ) so a file synced into a shared vault never runs on a click (assumed 2026-11-27, confirmed by the owner 2026-12-08).
- Bytes cross the Tauri bridge raw: an add sends the file as the request body with the vault, note
  and file name percent-encoded in headers; a read answers with an `ArrayBuffer`.
- Renaming an attachment is an operation (`ops::rename_file_links`), like renaming a note; no client
  offers it yet.
- `vault init` does not create the folder; the first add does.
