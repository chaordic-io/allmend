---
title: 'Architecture diagrams are Mermaid''s C4 diagrams; LikeC4 is not built'
date: 2026-12-01
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, dependencies]                     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.48]                     # the docs/SPEC.md section(s)
tests: [app/src/shell/editor/diagram.test.ts]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---
## Trigger

LikeC4 diagrams were queued after the notes round (owner, 2026-11-27: "how difficult would it be
to support editing of LikeC4 and Mermaid in code mode…"; Mermaid built then, LikeC4 later). The
proposal (docs/proposals/likec4.md) found that the recommended build adds 82 npm packages from a
project with essentially one maintainer, two of them BlueOak-1.0.0 (outside deny.toml's
allow-list); LikeC4's own look would also need Graphviz (EPL-2.0, turned down before for elkjs), an
OFL font and a looser desktop CSP. It was parked for the owner. Product owner, 2026-12-01: "agree,
skip likeC4, rely on Mermaid".

## Decision

LikeC4 is not built. Architecture diagrams are drawn with Mermaid's own C4 diagrams
(`C4Context`, `C4Container`, …) in a `mermaid` fence, through the existing pipeline (R-3.6.48);
a test pins that both draw. No dependency and no licence exception is added.

## Alternatives turned down

- LikeC4 read by its own parser and drawn by Mermaid (§Q1 (a) of the proposal): 82 packages, a
  licence exception, a single maintainer.
- LikeC4's own look (§Q1 (b)): Graphviz under EPL-2.0, an OFL font, `wasm-unsafe-eval`.
- LikeC4's interactive viewer: 262 packages, inline styles the CSP refuses, fonts from a CDN.

## Where

R-3.6.48 (Mermaid diagrams); docs/proposals/likec4.md (dropped).
