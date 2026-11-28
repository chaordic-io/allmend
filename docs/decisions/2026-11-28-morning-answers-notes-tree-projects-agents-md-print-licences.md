---
title: 'Morning answers: notes tree, projects, AGENTS.md, print, licences and procedures'
date: 2026-11-28
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.3", "3.6", "3.7", "3.10"]
tests: []
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The overnight run of 2026-11-27→28 took the conservative choice on every unsettled point and lined
them up as 16 numbered questions, each with a recommendation. The product owner answered "Take
recommendations on all." (2026-11-28)

## Decision

Each point as recommended; the spec's *(assumed …)* markers for them are removed.

1. Notes tree: a click on a folder (or Enter) opens its `index.md`, which has no row of its own;
   the chevron or the arrow keys open and close it; a folder without one opens and closes on a
   click; the tree's own top level lists its `index.md` as "index" (SPEC R-3.6.41; 06 "Notes tree").
2. "Mark as project" on an `index.md` whose `type:` names something else is refused, not replaced
   (R-3.10.22).
3. `lint --fix` moves a single-note project to `<Name>/index.md` beside it (R-3.1.56).
4. Saving a capture with a new `#Name` project asks "New project “X” in:", the root selected;
   Enter keeps it (R-3.7.15).
5. A save whose preview has not come back makes the new project at the root without asking
   (R-3.7.15).
6. A folder in or inside `views/` or `attachments/` can't be marked or hold a new project; marking
   a folder that does not exist is `notFound` (R-3.3.58, R-3.10.22).
7. Review question vault-core-vault-history#1: the AGENTS.md guide refresh on open is skipped when
   the vault is synced and the member's role can't write (a viewer), leaving it to an owner's or
   editor's device (R-3.3.72; to build).
8. Save as PDF opens the same print dialog as Print (R-3.6.52).
9. Tables: a proposal for GitHub-style pipe tables, parsed by the core and rendered in the live
   view, before anything is built (to write).
10. The npm licence exception for robust-predicates 3.0.3 (Unlicense, via mermaid) stands.
11. Confirmed as built: the Q8 vs Q15 exact-spelling tie-break; a typed `@id` passes through
    capture; `query` blocks search their own vault; MCP stdio uses the vault's zone; rescheduling an
    offset time rewrites it as `Z`; undoing one file of a folder case rename on case-folding storage
    is refused while others remain; a typed `#tag` matching the list's own tag counts as it; moving a
    project's `index.md` into a non-project folder is allowed; fixed-format date chips show weekday
    and full date; remote images are not remembered after loading; bare `3/4` is text in capture but
    a date in the field, with its own year rule; the cli-windows CI job is the first Windows build.
    Still to check by hand on a desktop: the webview following a zone change, the pdf.js worker
    under the CSP.
12–16. Procedures (docs/proposals/procedures.md, now accepted): a branch comes from the procedure as
    it is when chosen, with a notice when it changed since the run started; a project procedure's
    run goes into the project's `index.md`, a vault-wide one into the Inbox, changeable when
    starting; loops are allowed, lint warns after 10 passes; a project offers its own procedures
    first, then the vault's, elsewhere only vault-wide ones; built right after people + agents,
    before LikeC4.

## Alternatives turned down

The other options of each question, as listed with it: for 1, listing `index.md` by its title or
as "index" everywhere; for 7, refreshing always, or skipping on any synced vault unless this device
can write; for 12, the version the run started with (needs version history) or copying every
branch at start; for 13, a note per run or always the Inbox; for 14, no loops; for 15, every
procedure everywhere; for 16, after version history or later.
