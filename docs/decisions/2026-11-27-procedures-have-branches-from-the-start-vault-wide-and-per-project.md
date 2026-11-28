---
title: 'Procedures have branches from the start, and exist vault-wide and per project'
date: 2026-11-27
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner asked how to do "more complex SOP-style workflows with decision points. Document
them in a note, and point a task at it, or something more sophisticated?" (2026-11-27). Offered:
a procedure as a note, a run as a task tree, decision points as the decision handoff
(docs/proposals/agent-collaboration.md), with branches as a possible third layer. Answer: "I think
we want to support branches straight away. For procedures, I think we need to have global ones, and
project based ones, in their own folder." Then: "Or maybe procedures can be defined anywhere, but we
mark them, via UI, stored as front-matter in source?"

## Decision

- Procedures are built with branches from the first version: a decision's option continues the run
  with a section of the procedure, and only the branch chosen is added to the run.
- There are vault-wide procedures and a project's own procedures.
- How a note becomes a procedure (its own folder, or marked anywhere in its front matter) is still
  open: docs/proposals/procedures.md §Q0.

## Alternatives turned down

- A note and a task pointing at it, with no branches: the product owner wants branches straight away.
- A workflow engine with its own format (BPMN, YAML state machines): a second format beside the
  markdown files, state outside them, and many moving parts (E1); proposals/procedures.md §4.
