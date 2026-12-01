---
title: Note embeds are resolved whole by the core in one call and drawn by the print renderer
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, notes]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.40, R-3.6.106, R-3.6.52, R-3.6.36]
tests:
  - crates/vault-core/src/session/tests/embeds.rs (r_3_10_40_embeds_over_any_link_graph_end_and_cut_every_cycle, the section, limit and budget tests, r_3_10_40_many_large_embeds_stay_fast)
  - app/src/shell/print/ReadOnlyNote.test.tsx (the frame, nesting, cuts, read-only; over any embed tree)
  - app/src/shell/editor/noteEmbedPreview.test.ts (which embeds draw, the cursor, keep a note with 50 embeds within one frame per update)
  - app/src/shell/print/print.test.tsx (draws a note's embeds as on screen)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The notes round's step 6, note embeds (docs/proposals/notes-round.md §3.3; the product owner chose
embeds for the first release in docs/decisions/2026-11-30-first-release-adds-templates-a-daily-note-button-note-embeds.md).
The proposal fixed the shape of the core's answer (`embed(from, link) -> Embed { path, title,
heading, start_line, text, truncated }`) and the reuse of the print view's renderer, but left open
where the depth and cycle rule runs, how the embedded text's links get their states, and how much
one embed may draw in all.

## Decision

- **One call per embed, the whole tree in it.** `Session::embed` (R-3.10.40) resolves the embed,
  cuts the note or section, parses the cut text, gives each of its links' states (resolved from the
  embedded note), and resolves the embeds alone on their lines inside it the same way, recursively,
  with the depth (3) and cycle rule applied in the core. The app makes one `embed` call per drawn
  embed per vault revision and parses nothing; print awaits one answer per embed.
- **A budget of 50 notes per call.** Depth 3 and 300 lines alone leave a note of 300 embeds of
  notes of 300 embeds unbounded in practice (27 million drawings); after 50 notes drawn by one
  call, in reading order, an embed is `limit` and draws as its plain link. At most 50 × 300 lines
  per embed.
- **The print renderer is the read-only renderer.** `NotePrint`'s parts moved into
  `app/src/shell/print/ReadOnlyNote.tsx` (`ReadOnlyNote`, the embed frame and chips), with a small
  environment (`print`, the vault, the revision, how to open a note or a link); print is
  `ReadOnlyNote` with `print: true`, the editor's embed widget the same with `print: false`, where
  links are clickable chips (not `cm-link-chip`s, which the editor's preview card would read as
  links of the open note). The task-list print moved to `TaskListPrint.tsx` so the two modules
  don't import each other.
- **The editor's rule for "alone on its line"** (`aloneOnLine` in specs.ts) and the core's
  (`embeds_inside`) are the same test (the line, trimmed, is the embed); the app decides only for
  the open note's own embeds; inside an embed it follows the lines the core answered for.

## Alternatives turned down

- **The app recursing, one `embed` call per nested embed**: the depth and cycle rule would live in
  the UI, a note of nested embeds would take many round trips, and print would have to wait for an
  unknown number of loads.
- **A separate `linkStates` call per embed** for its chips: a second round trip per embed for what
  the core has at hand while it cuts the text.
- **A nested CodeMirror per embed**: the proposal's option already turned down (two editors, two
  save paths in one view).

## Conventions taken during the build

- The section's heading line is left out of the embed's text (the header names it), as the
  whole note's title heading is.
- "Show the rest in the note" opens the note at its first line not shown; print ends a cut embed
  with "…".
- A double-click on the frame opens the note, but not on a link or a button inside it.
- An embed whose target has no extension but names a file draws as that file (`file`).
- The header of an embed written in the open note is the link's chip to the preview card
  (R-3.6.97); nested headers are not (their links are written in other notes).
- The editor widget passes only hover events to the editor (for that card); clicks, keys and
  double-clicks stay the embed's own.
