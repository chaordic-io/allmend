---
title: Lake is the default colour scheme
date: 2026-12-04
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.155]            # the docs/SPEC.md section(s)
tests: [app/src/test/e2e/shell.e2e.ts, app/src/theme/theme.test.ts, app/src/shell/views/AppearanceSetting.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04: "Let's make Lake the default theme."

## Decision

A device that has picked no colour scheme shows Lake (blue): `DEFAULT_SCHEME = "lake"` in
app/src/theme/theme.ts. This replaces the assumed default, Meadow, in
2026-12-04-colour-schemes-as-token-sets-meadow-the-default-and-a-refres; everything else in that
decision stands. A device that has already picked a scheme keeps it. All six schemes stay (still
assumed, not confirmed).

## Alternatives turned down

- Meadow (green), the agent's recommendation: the owner chose Lake.
