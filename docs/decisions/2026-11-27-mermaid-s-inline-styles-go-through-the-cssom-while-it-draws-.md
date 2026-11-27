---
title: 'Mermaid''s inline styles go through the CSSOM while it draws, not the page''s policy'
date: 2026-11-27
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.48, R-3.6.40]
tests: [app/src/shell/editor/diagram.test.ts, app/src/test/e2e/diagrams.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Drawing a Mermaid diagram logged "Refused to apply inline style" errors in the browser console
(the drawing worked). Root cause: while it draws in the hidden measuring element, Mermaid sets
`style` attributes (d3 `attr("style", ...)`, about a dozen for a two-node flowchart) and inserts a
`<style>` element into the SVG; `style-src 'self'` refuses both. On WebKit, parsing markup that
carries inline style is refused too, which Mermaid's DOMPurify pass and our DOMParser both do.

## Decision

For one render at a time, scoped to elements inside the measuring host (shell/editor/diagramStyles.ts):
`setAttribute("style", v)` becomes `style.cssText = v` (CSSOM, allowed), a `<style>` inserted
there goes into a constructed stylesheet adopted by the document instead, and when Mermaid reads
the enclosing element's `innerHTML` to serialise it, each inline style is moved to a numbered data
attribute. After the render, the styles and rules are written back into the SVG text as text, so
the `<img>` draws exactly what Mermaid drew. The patched DOM methods are restored when the render
ends. Measuring now also sees the theme's CSS, which the refused `<style>` used to hide.

## Alternatives turned down

- An offscreen iframe with its own srcdoc CSP: srcdoc, about:blank, blob: and data: frames inherit
  the page's policy, so it can't be looser; a separate frame document needs `'unsafe-inline'`.
- `'unsafe-inline'` or hashes in `style-src`: weakens the policy (R-3.6.40), and hashes can't cover
  dynamic style attributes.
- Drawing in a shadow root: Mermaid's renderers look elements up with `document.querySelector`, so
  every diagram type failed to draw; and a shadow root doesn't lift the policy anyway.
- Drawing in an inert document: no layout, so text measures as zero.

## Tried and abandoned

- Moving inline styles to attribute-selector rules with `!important` for the image: changes the
  cascade (inline style ranks above every normal rule); writing the attributes back as text keeps it.
