---
title: 'Second answers: attachments, capture, history, vault purge, title links, tables, first release'
date: 2026-11-28
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, server]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.6", "3.8", "3.10"]
tests: []
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The second batch of points the overnight run and the day's builds had assumed, each asked with a
recommendation; answer: "Take your recommendations. I want tables yes. After 3a, it would be nice to
have a new verification build to test out." (product owner, 2026-11-28)

## Decision

- **Confirmed as built** (spec markers removed): an attachment name with nothing usable left is
  `attachment`; file sizes in steps of 1,024 as kB, MB, GB; an unresolved embed reads "<name> isn't
  in this vault"; a refused file open says "Couldn't open <name>" with the reason and offers nothing
  else; Ctrl/Cmd-click on a plain link to a file opens it as its card does; several dropped files are
  one link per line; pasted images are named with the locale's date and time; in the task panel a
  file other than a PDF opens as a file card does; on Unix an executable file is refused unless its
  extension is a known document type; a token typed for a single-valued field wins over a phrase;
  `#2027` names a project; `>Note` with `#Project` goes to the note with a `@project` token; the
  triage picker offers no "None"; a merge this side won entirely is recorded as a modification by
  this device; dates in Changes and history show the year also this year; `system` changes are
  listed only unfiltered; only the account owner transfers a vault's account; the nested-vault walk
  that reaches its bound makes the folder a vault; a non-http(s) link in a task title stays text.
- **Deleted vaults are purged 30 days after deletion;** until then the account owner can restore
  the vault (SPEC R-3.8.12; to build).
- **Title links and the editor:** a task title link the core can't resolve says "“<target>” isn't in
  this vault"; Ctrl/Cmd-click on a web address in the editor opens it in the browser; a failed open
  keeps the attachments' "Couldn't open …" message; the task list's screen-reader key hint names
  Mod+Enter (R-3.6.13, R-3.6.14, R-3.6.19; to build).
- **Empty `type:`:** marking a folder as a project treats an empty `type:` as unset and writes
  `type: project` (R-3.10.22; review question vault-core-format#4; to build).
- **Tables** (docs/proposals/tables.md): accepted as designed (drawn off the cursor, edited as text),
  with an "Insert table" toolbar button, built after statuses + priority.
- **First release:** after people + agents, so the pitch's handing agents work and their decision
  handoffs are true at launch (docs/proposals/business-model.md, Positioning).
- **A verification build to test** after statuses + priority (and after each step, as now).

## Alternatives turned down

The other options offered with each point; for the purge: deleting at once, or keeping data until an
operator purges it.
