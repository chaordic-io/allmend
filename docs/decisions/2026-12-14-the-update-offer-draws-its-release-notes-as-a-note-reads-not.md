---
title: 'The update offer draws its release notes as a note reads, not as raw markdown'
date: 2026-12-14
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.168]            # the docs/SPEC.md section(s)
tests: [app/src/shell/updates/Updates.test.tsx, app/src/shell/print/ReadOnlyNote.test.tsx, app/src/shell/print/layout.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

After 0.1.4 was released, the product owner wrote: "I believe the release notes in app are shown as
raw textual markdown. Can we make it render markdown?" The update offer (R-3.6.168) showed the
release's notes as plain text, with their `##`, `-` and `**` as typed.

## Decision

The offer draws the notes as the app draws a note read-only: the core parses them
(`parseNote`, which needs no vault; only vault-core reads markdown), and the renderer that print,
note embeds and version history share (`ReadOnlyNote`) draws headings, lists, bold, code and links.
Until the parse is in, or if it fails, the notes show as written, so they are never missing.

The notes files are wrapped at about 100 columns, and the renderer draws a note line by line as
the editor shows it, so each paragraph broke where its file does. The notes are drawn with
`reflow` (`app/src/shell/print/layout.ts`): a plain line that goes on from a line of text (a
paragraph's or a list item's next line) joins it with a space, as a soft line break reads.
Headings, list items, checkboxes, blocks and empty lines start their own. Print, embeds and
version history keep the editor's lines.

Links open in the system's browser: an absolute web address as it is, a relative one (the notes
link `0.1.3.md`, `../../LICENSE`, `../help/…`) from the notes' file as tagged,
`https://github.com/<repo>/blob/v<version>/docs/release-notes/`, found from the release page. A link
that is no http(s) address opens nothing.

The renderer takes text drawn outside any vault: its `vault` is then `null`, a `query` block reads
as its code, a `stats` block draws nothing, and embeds read as their links.

## Alternatives turned down

- A markdown library in the app for the notes alone: a second reader of markdown beside vault-core
  (CLAUDE.md, "One implementation of the format").
- HTML made from the notes at release time and put in `latest.json`: HTML from the network drawn in
  the app, and a second renderer to keep in step with the app's look.
- Writing the notes files unwrapped instead of reflowing them: every release's notes, and the docs'
  wrapping convention, would change for one view.
- Leaving out the notes' Downloads and Signing sections in the app: not asked for; the notes are shown
  whole as before.
