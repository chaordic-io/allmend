---
title: A section link whose heading is gone shows as missing, and Linked from leaves out a note's links to itself
date: 2026-12-10
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.96, R-3.6.166]  # the docs/SPEC.md section(s)
tests: [app/src/shell/editor/linkChips.test.ts, crates/vault-core/src/session/tests/links.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Two follow-ups found while building the procedures guidance, reported to the product owner with
the fix recommended; the owner, 2026-12-10: "Please continue with the follow ups."

- A heading link (`[[Plan#Budget]]`) whose heading was deleted or renamed still drew as a working
  note chip, "Plan › Budget". The core already answered `heading_found: false`; the chip never read it.
- A note's "Linked from" listed the note's own links to its headings and to itself, which the graph
  already counts for nothing (docs/spec/02-queries.md "The graph").

## Decision

- **The chip (R-3.6.96):** a heading link whose heading isn't in the note draws as a missing link
  (dashed, warning icon) with the text a note chip would have (`Title › Heading`, or the link's own
  text), named "Missing link: “Budget” isn't in “Q3 plan”" (a new message, in every catalogue,
  worded as each catalogue's "missing link" and its embed's "has no heading"). It still opens the
  note, and the link's card and commands are unchanged: the note is there, only the place in it isn't.
- **Linked from (R-3.6.166):** `Session::backlinks`, which only the app's panel reads, leaves out
  links whose source is the note itself. The index's backlinks (R-3.2.23), which MCP `backlinks` and
  a task's "mentioned in" read, keep every link.
- **One entry per line (R-3.6.166):** found while checking the screenshot: a line with two links to
  the note was listed twice with the same excerpt. The panel's backlinks (a note's "Linked from" and
  a task's "mentioned in") now list a line once.

## Alternatives turned down

- **A separate "missing section" chip style:** a third look for one case; the missing link's look
  already says "this points nowhere", and the name says which part is missing.
- **A missing-section chip that no longer opens the note:** the note exists; opening it is the way to
  find where the section went.
- **Leaving self-links out of MCP `backlinks` too:** an agent asking what links to a note gets
  exactly what resolves there (R-3.2.23); a change to a published tool's answer is not part of this
  fix.
