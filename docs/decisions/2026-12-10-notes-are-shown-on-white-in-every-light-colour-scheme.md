---
title: Notes are shown on white in every light colour scheme
date: 2026-12-10
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.155]            # the docs/SPEC.md section(s)
tests: [app/src/theme/schemes.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-12-10: "I noticed in the default theme, notes are slightly off/light blue on
the background. I think notes in particular, unless using dark mode or a darkmode-type theme,
should always have a white background." Lake's page ground is `#f8f9fc`; a note was drawn on it.

## Decision

- Each colour scheme gets a `paper` token: `#ffffff` in its light version, its own page ground
  (`bg`) in its dark version, so dark modes look exactly as before.
- The pane that shows a note takes the paper, and so does the main area around a single pane;
  `--bg` is set to the paper inside, so what is drawn on the page's ground there (fades, edges)
  matches it. Task lists, views and the other places keep the scheme's page ground.
- The paper is one of the grounds the scheme test checks for contrast (text, muted text and the
  accent at 4.5:1).

## Alternatives turned down

- **Every light scheme's page ground white everywhere:** the owner asked for notes; the tinted
  ground elsewhere was chosen with the schemes (2026-12-04) and stays unless asked.
- **A white card inside the tinted page:** a frame around the note the owner didn't ask for, and
  less writing width on a narrow window.

## Conventions taken during the build

- A note is found by the shown tab's `.note` element (CSS `:has`, already used in the stylesheet);
  a hidden tab's note never counts. In a split view only the note's pane is white.
