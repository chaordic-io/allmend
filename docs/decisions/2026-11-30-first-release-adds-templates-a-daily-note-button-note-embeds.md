---
title: 'First release adds templates, a daily-note button, note embeds, an outline panel, bookmarks, math and tabs'
date: 2026-11-30
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, notes]                     # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---
## Trigger

Product owner, 2026-11-30: "With the current scope, are there significant features from Evernote or
Obsidian that we are missing?" I listed the gaps with sizes. Asked which go into the first release,
the owner chose: the recommended five except Evernote import ("No need for evernote import"), plus
bookmarks, math and tabs.

## Decision

Before the stop at app sync, the first release adds a **notes round** of seven features:

1. **Templates:** new note or task from a template note, with date variables (~4 h).
2. **Daily note in the app:** a "Today's note" command and shortcut that opens or creates the daily
   note at the configured path (01-vault-format "Daily notes") (~2 h).
3. **Note embeds:** `![[Note]]` and `![[Note#Heading]]` shown inline, read-only, in the live preview
   (today a note embed stays a link, R-3.6.36) (~4 h).
4. **Outline panel:** the note's headings; click to jump (~2 h).
5. **Bookmarks:** pin notes, searches and views to the sidebar (~3 h).
6. **Math:** `$…$` and `$$…$$` rendered with KaTeX in the editor and in print (~2 h).
7. **Tabs and split view:** several notes open as tabs, two side by side (~6 h).

Each is designed as a proposal section with its questions answered by recommendation (marked
assumed in the spec) under the autonomous rule, unless the owner answers first.
Queue place: after friendlier linking (both are editor work), before LikeC4.

## Alternatives turned down

- Evernote import (.enex): the owner said no need.
- Unlinked mentions: folded into insights if at all.
- Out of scope for now: OCR, canvas, a plugin system, email-in and scanning, footnotes, block
  references and aliases (format changes, later together).

## Where

Spec: to be added with each feature (R-3.6.x, 06-ux "Notes"). Work file order and STATUS roadmap.
