---
title: 'PDF search is always on, with no switch'
date: 2026-12-02
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [search]               # one or two of the spec's areas, e.g. invoicing
spec: ["R-3.2.48", "R-3.6.135", "R-3.3.76"]
tests:
  - crates/vault-core/src/session/tests/pdfs.rs r_3_2_48_pdf_reading_is_always_on_and_an_old_switch_file_is_ignored
  - "app/src/core/wasm.test.ts reads PDFs whatever an earlier build kept for its switch (always on, §Q8 (b))"
  - "app/src/shell/search/PdfSearch.test.tsx reads PDFs again after the confirmation, and has no switch: PDFs are always read (§Q8 (b))"
  - app/src-tauri/tests/core_bridge.rs r_3_2_48_the_pdf_commands_and_the_vault_s_scan_cross_the_bridge
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/pdf-search.md §Q8 asked whether reading PDFs is on by default: (a) on, with a
per-device switch "Search inside PDFs"; (b) on, with no switch; (c) off until turned on. While the
owner was away the feature was built on the recommended (a), as an assumption. On reviewing the
agent's assumptions the product owner answered (2026-12-02): "PDF search should be on, just like
notes and tasks. Why would it be off?"

## Decision

- §Q8 is (b): the text of every PDF in the vault is read and searched on every device, as notes and
  tasks are. There is no "Search inside PDFs" switch anywhere: not in Settings → Search (which keeps
  the counts, the progress, "Not fully read" and "Read PDFs again"), not in the CLI or MCP, not in
  the desktop or web core.
- The index status's `pdfs` has no `enabled` field any more, and `allmend index status` no longer
  says "PDFs: not searched on this device".
- `.allmend/local/extract/settings.json`, where the built switch was kept, is no longer read or
  written. A copy an earlier build left on disk is ignored and left in place: user files are never
  deleted for a setting that is gone. The same goes for the web build's `pdf-search:<vault>` entry
  in the browser's local storage.
- The machinery "Read PDFs again" needs (a pass's cancel flag, so the PDF being read keeps nothing
  of that read) stays; it no longer serves a switch.

## Alternatives turned down

- (a) The switch as built: the owner sees no reason for PDF search to be off, and a setting that
  only takes a feature away is one more thing to explain.
- (c) Off until turned on per device: the same reason, more strongly.
- Deleting an old `settings.json` on open: it would remove a user file for nothing; ignoring it
  costs nothing.

## Tried and abandoned

- The switch itself (built 2026-12-02 on the assumed (a)): per vault on each device, kept in
  `.allmend/local/extract/settings.json` (atomically) and in the browser's local storage, stopping
  a running pass and removing the PDFs' pages from the index when turned off. Removed with its
  tests, its desktop command `core_set_pdf_search`, the web binding `setPdfSearch` and its two
  catalogue keys in all twelve locales.
