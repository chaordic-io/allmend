---
title: 'KaTeX becomes a direct dependency, drawing formulas as MathML'
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, notes]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.73, R-3.6.102]
tests:
  - app/src/shell/editor/math.test.ts (runs untrusted, as MathML only; draws 500 formulas within 100 ms)
  - app/src/shell/editor/mathPreview.test.ts (keep a note with 500 formulas within one frame per update)
  - app/src/csp.test.ts (the policy, unchanged)
  - crates/vault-core/src/format/tests.rs (r_3_1_73_the_currency_guard_keeps_prices_text, math_props)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The notes round's step 2, math (docs/proposals/notes-round.md §3.6; the product owner chose
math for the first release in docs/decisions/2026-11-30-first-release-adds-templates-a-daily-note-button-note-embeds.md).
§Q18's recommended answer, built as an assumption until the owner answers: KaTeX rendering to
MathML.

## Decision

- **KaTeX 0.18.10 is a direct dependency of the app** (`app/package.json`, pinned exactly), the
  version Mermaid 12.3.0 already pulls, so the lockfile keeps one copy (`npm ls katex`: deduped).
  Licence MIT (in deny.toml's allow list; `make app-licences` checks it). It is loaded lazily, in
  its own chunk, only when a note shows a formula (`app/src/shell/editor/math.ts`), as Mermaid is.
- **Output is MathML only** (`output: "mathml"`): the platform's own math engine lays it out
  (MathML Core in Chromium 109+, Firefox and WebKit), so KaTeX's stylesheet (28 KB) and its 20
  woff2 fonts (296 KB, some glyph data under the SIL OFL 1.1) are not shipped, and the content
  security policy stays `style-src 'self'; font-src 'self'` (src/csp.test.ts unchanged). A test
  pins that KaTeX's MathML holds no `style` attribute, link, picture or stylesheet for formulas
  that use colour, spacing and the commands `trust` refuses.
- **Options:** `trust: false` (no `\href`, `\url`, `\includegraphics`, `\html…`), `maxExpand: 1000`
  (a self-expanding macro is an error, not a hang), `strict: "ignore"`, and `throwOnError: true`:
  the app catches the error and draws the source itself in the error colour with the reason as its
  tooltip. The proposal said `throwOnError: false` "with our own error drawing"; with `false` KaTeX
  draws the error itself and the app would have to find it in KaTeX's markup to know there was
  one, so the error is caught instead (same look, one source of truth for it).
- **DOM, not strings:** `katex.render` builds the nodes into the widget's element; no
  `innerHTML` of a string anywhere.
- **Supply chain (E6):** one more direct dependency, already in the tree and audited by `npm
  audit` with the rest; it has one runtime dependency of its own (`commander`, for its CLI, never
  imported by the app's chunk).

## Alternatives turned down

- **KaTeX's HTML output with its stylesheet and fonts** (§Q18 (b)): identical in every engine, but
  about 330 KB more, a font licence to carry, and HTML output writes inline `style` attributes,
  which `style-src 'self'` without `'unsafe-inline'` blocks; a policy change for formulas was not
  worth it.
- **MathJax** (§Q18 (c)): several MB with its fonts and a second dependency, where KaTeX is already
  in the tree.
- **A second KaTeX version** (a newer one than Mermaid's): two copies of the same library in the
  bundle; the one Mermaid pulls is current.
- **Leaving KaTeX transitive and importing it anyway:** an undeclared dependency could vanish or
  change with a Mermaid update; the import must be declared and pinned.
