---
title: The owner confirms the run preview's assumptions
date: 2026-12-10
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.118, R-3.10.54]   # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/tests/preview_run.rs, app/src/shell/notes/procedures.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The four assumptions of procedures step 7 (decision
2026-12-10-the-run-preview-runs-start-procedure-without-applying-it) were put to the product owner
with a recommendation each; the owner, 2026-12-10: "your recommendations."

## Decision

The behaviour stands as built and is settled in the spec and the proposal:

- **(f)** The steps under "Then: <section>" are dated as if the option were decided today; the day it
  is decided isn't known yet (R-3.6.118).
- **(g)** An option leading back to a section already open above it is named, not opened again
  (R-3.6.118).
- **(h)** While a value is refused, the preview region says the preview returns once the values fit;
  no earlier preview is shown (R-3.6.118).
- **(i)** A preview step's title drops only the `@` tokens; links, tags and other markdown show as
  written, as task lists show a title (R-3.10.54).

## Alternatives turned down

The options put with each question: dates left out under "Then:"; a loop opened again (bounded);
the last good preview kept on a refusal; all markdown stripped from titles. Each was turned down for
the reasons in docs/proposals/procedure-guidance.md.
