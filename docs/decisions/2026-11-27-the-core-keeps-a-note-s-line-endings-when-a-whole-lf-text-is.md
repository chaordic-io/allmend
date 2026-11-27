---
title: 'The core keeps a note''s line endings when a whole LF text is written over it'
date: 2026-11-27
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.4, R-3.3.43, R-3.6.20]
tests: [crates/vault-core/src/format/line_endings.rs, crates/vault-core/src/session/tests.rs (r_3_1_4_*), crates/vault-wasm/js/test/wasm.test.ts, app/src/shell/editor/NoteEditor.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The editor round found that editing a note whose lines end in CRLF wrote the whole note back with
LF: CodeMirror holds LF text and the editor saves it with `write_note`, so every line changed,
against minimal writes (R-3.1.25) and against Windows editors.

## Decision

`Session::write_note` maps the incoming text onto the line endings of the version it was made from
(the current note, or the merge base when the save is merged) with `format::keep_line_endings`:
when the text has no CR and that version has CR or CRLF terminators, a line diff (the merge's
Myers diff) pairs the lines; a kept line, or a line edited in its place, keeps its terminator; an
added line ends in LF, as R-3.1.4 already says for lines the core adds (an empty line straight
after a lone CR ends in CR, so it does not fuse into one CRLF break). A text with a CR of its own
is written as given. The editor keeps sending its LF text, and normalises the core's text to LF
before applying it as a minimal change (a CR in a CodeMirror change would add a line).

## Alternatives turned down

- The editor maps the endings itself before saving: a second implementation of a format rule
  outside vault-core (E12), and MCP or CLI writers of LF text would still flatten CRLF notes.
- New lines take the file's dominant ending: R-3.1.4 already settles that the core's added lines
  end in LF.
- CodeMirror's `lineSeparator` set to the note's ending: works only for files with one ending, and
  leaves mixed files and merges unsolved.

## Amendment

- Amendment ("All recommendations." (product owner, 2026-11-27)): lines the core adds now take the
  note's dominant line ending (CRLF when most of its terminated lines end in CRLF, else LF), in
  `keep_line_endings` and in every operation that inserts lines (`ops::adopt_line_endings`); the
  alternative turned down above is now the rule, and "an added line ends in LF" no longer holds
  (R-3.1.4, docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md).
