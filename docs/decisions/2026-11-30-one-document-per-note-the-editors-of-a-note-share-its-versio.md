---
title: "One document per note: the editors of a note share its version and its save"
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, notes]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.109, R-3.6.20]
tests:
  - app/src/shell/editor/sharedNote.test.tsx (two panes on one note: typed in one, shown in the other, saved once; an inactive tab's unsaved text saved in every way its editor goes; reopened before its save lands; a failed save kept and saved later)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The notes round's step 7 (docs/proposals/notes-round.md §1, §3.7): "each `NoteEditor` loads, saves
and tracks its revision on its own, so the same note open twice would race its own saves". The
proposal settled "the second editor follows the first's transactions (CodeMirror's split-view
pattern), so there is one save path, one revision" as a technical convention.

## Decision

- **The document lives outside the editors.** `app/src/shell/editor/sharedNote.ts` keeps one
  `SharedNote` per (core, vault, path) while any editor shows the note: the version a save expects,
  the edit counters, the pending save and its timer, the re-read after an outside change, the
  notes tree's "save before rename" registration and the text left unsaved by a failed save. Each
  `NoteEditor` joins it as a member with its own CodeMirror view (cursor, scroll, undo history,
  widgets, parse).
- **Forwarded transactions.** A change typed in one view (not from the core, not forwarded) is
  dispatched into every other member's view with a `fromTwin` annotation and outside its undo
  history, and schedules the one save. A change from the core is dispatched into each view by the
  document (`applyDocument`), so no view forwards it.
- **The last editor saves.** An editor leaving while another of the note stays only leaves. The
  last one saves what isn't saved; if that fails the text is kept (`unsaved.ts`) and a toast says
  so, as before. An editor opening the note while that save runs waits for it before reading, so a
  tab shown again at once never opens the note from before the save.

## Alternatives turned down

- **A leader editor and followers**: the leader's component would own the save; when it closes
  first, the save path would have to move to a follower mid-flight.
- **Each editor saving on its own, merging conflicts**: the core would merge the note with itself
  on every keystroke pause and could make conflict callouts out of one person's typing.
- **One CodeMirror view moved between panes**: one cursor and one scroll for two panes, which is
  not what a split is for.
