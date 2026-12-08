---
title: 'A formatting toolbar, styling on every edit, and lists that continue on Enter'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.6"]         # the docs/SPEC.md section(s)
tests: ["app/src/shell/editor/FormatToolbar.test.tsx", "app/src/shell/editor/formatting.test.ts", "app/src/shell/editor/diagram.test.ts", "app/src/shell/editor/diagramWidget.test.ts", "app/src/shell/editor/mermaidTokens.test.ts", "app/src/shell/editor/attachments.test.tsx", "app/src/csp.test.ts", "app/src/test/e2e/editing.e2e.ts", "app/src/test/e2e/diagrams.e2e.ts", "app/src/test/e2e/attachments.e2e.ts", "crates/vault-core/src/format/tests.rs: r_3_1_63", "crates/vault-core/src/session/tests.rs: r_3_6_49", "crates/vault-wasm/js/test/wasm.timing.test.ts: R-3.6.49", "app/src-tauri/tests/core_bridge.rs: core_parse_note"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-27: "When viewing a note (not in source mode), would it be possible to
have some buttons for headers, bold, bullet points etc in the header? Also, quicker rendering of
style (as soon as we have a hint), and also, when doing bullet points, or tasks, enter should
pre-fill continue making bullet points or todos." The agent proposed a toolbar, re-parsing through
the core on every edit (approach A) and list continuation; the product owner: "let's do your your
recommendations."

In the same round: "images don't render inline in preview/graphical editing. They should, shouldn't
they?", and "how difficult would it be to support editing of LikeC4 and Mermaid in code mode, and
rendering in preview/graphical mode (with code editing if clicked into)?", then "yes" to Mermaid in
this round, LikeC4 as a later step.

## Decision

- **Inline styles in the parse (R-3.1.63).** The core reports strong, emphasis, strikethrough (`~~`
  only, as in Obsidian) and code spans with their delimiter runs. Strikethrough is now recognised by
  pulldown-cmark; its tildes are kept in heading text, link text and the text scanned for wiki links
  and tags, so those read exactly as before.
- **Styling on every edit (R-3.6.49).** The editor asks the core (`parseNote`: Tauri command
  `core_parse_note`, vault-wasm `parseNote`, both `vault_core::session::parse_note`) to parse its
  unsaved text on every edit, one parse at a time with the latest text next; the 800 ms save debounce
  (R-3.6.20) is unchanged and separate. Bold, italic, strikethrough and code are styled, their
  delimiters hidden off the cursor's lines.
- **Performance.** A test parses a 2,000-line note (headings, tasks with tokens, links, tags, styles)
  through the release WASM build in Node and asserts the median of 15 runs, after a warm-up, is under
  16 ms, crossing into JavaScript included. The median of repeated runs keeps it from failing on one
  slow run. Two quadratic steps in the parse were made linear (token-span filtering and attaching
  links and tags to tasks, now binary searches), taking the native parse from 5.1 ms to 2.3 ms, and
  the `wasm-release` profile moved from opt-level "z" to 3: 9 ms instead of 13 ms for the test note,
  for 1.25 MB instead of 1.10 MB gzipped (the line in the 2026-11-25 storage-bridge decision about
  opt-level "z" no longer holds).
- **Formatting toolbar (R-3.6.50)** above the text in the normal view, sticky, hidden in source mode;
  every action is a plain text edit computed from the core's parse of the current text (a stale parse
  is never acted on: the command waits for the core). Pressed states come from the same parse.
  Shortcuts Mod+B, Mod+I, Mod+K, Mod+Alt+1/2/3, Mod+Shift+8/7/9. Inside the note's text, Mod+K now
  makes a link rather than opening the command palette (R-3.6.3), as the accepted proposal said.
- **Lists continue (R-3.6.51).** Enter continues bullets, numbers (renumbering the following items
  while they count on) and tasks (a done task continues with an open one), keeps indentation and
  quote markers, and ends the list on an empty item; Tab and Shift+Tab indent and outdent. What a line
  is comes from the core's parse of it. Enter typed before the parse of the latest edit arrives inserts
  the line break at once and corrects it when the parse comes, keeping keys typed in between.
- **Inline images (R-3.6.36, R-3.1.23, R-3.1.24).** The failing forms were found to the root cause:
  every path form already resolved and rendered (checked in Rust, Vitest and e2e on the debug and
  release desktop builds and web Chromium and WebKit); `![[x.png|alt]]` did not, because `|` had no
  meaning and the target became `x.png|alt`, and a remote `![alt](https://…)` showed nothing, because
  the parse did not say an external link was an image. Now, in an embed only, the first `|` ends the
  target and the rest is the alt text (renames keep it) *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*;
  external image links carry `image: true`; a remote image is never loaded and shows as "Image from
  <host> (not loaded)", a plain link for http(s) only, until the product owner chooses between a
  "Load image from <host>" button, always loading and never loading *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*.
- **Mermaid diagrams (R-3.6.48).** A `mermaid` block, known from the core's `code_blocks`, renders as
  the diagram off the cursor's lines and as highlighted code on them or after a click. `mermaid`
  12.3.0, pinned exactly (12.4.0 was published that day and is excluded by the one-week rule;
  transitive dependencies resolved with `npm --before` a week back). MIT; 115 packages (MIT, ISC,
  Apache-2.0, BSD-3-Clause, dompurify under MPL-2.0 or Apache-2.0, Unlicense), no install scripts, no
  known vulnerabilities, about 4.1 MB (1.1 MB gzip) of lazy chunks loaded only when a note shows a
  diagram. Its optional ELK layout needs elkjs (EPL-2.0 or GPL-3.0, not on the licence allow list), so
  elkjs is replaced by a stub and diagrams use the classic dagre layout; whether to accept elkjs is
  open *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*. `securityLevel: "strict"`, SVG labels only, those keys
  locked against a diagram's `%%{init}%%`, and the SVG shown as an `<img>` from a `blob:` URL, so
  nothing in it runs and both content security policies stay unchanged.

## Alternatives turned down

- Styling from a UI markdown parser or a CodeMirror markdown language: only vault-core parses
  markdown (E12, R-3.6.12).
- Keeping the parse after the save's pause and making the save faster: styling would still wait for
  a pause; the save debounce protects history and sync from a write per keystroke.
- An incremental or cached parse: not needed once the two quadratic steps were removed and the WASM
  build optimised for speed; it would add state that can diverge from the full parse.
- Keeping opt-level "z" and returning JSON text instead of JS objects from WASM: measured slower (16
  ms against 13 ms for the test note).
- Blocking Enter until the parse of the latest edit arrives: keys typed in between would land before
  the line break.
- A different link shortcut to keep Mod+K for the palette inside the text: the accepted proposal
  named Mod+K, the common editor convention; the palette opens with Mod+K everywhere else.
- Making `|` an alias in every wiki link (`[[Note|alias]]`): changes resolution, backlinks and
  renames; a product question. Treating `|300` as an image width: the spec has no size syntax.
- Loading remote images: blocked by the CSP and a privacy question, waiting on the product owner.
- Mermaid: loosening `style-src` with `'unsafe-inline'` to put the SVG in the page; the `sandbox`
  security level (an iframe); `@codemirror/language` for a StreamLanguage (a small line scanner over
  the core's block content suffices); shipping elkjs.

## Tried and abandoned

- Re-parsing with the WASM build at opt-level "z", and with opt-level 3 only for vault-core and
  pulldown-cmark: the crossing into JavaScript stayed slow (13 to 15 ms); opt-level 3 for the whole
  module was needed.

## Conventions taken during the build

- Unwrapping a markdown link keeps the core's link text (inline markup inside it is dropped); a wiki
  link keeps the text between its brackets.
- Heading, list and quote actions apply to the selection's non-blank lines; an ordered list made from
  lines is numbered from 1.
- Tab on a list item that can't move consumes the key (no focus move); off a list item Tab moves the
  focus.
- The toolbar's buttons are icons (no letters to translate) with names from the catalogues;
  Alt and Shift are named per locale in tooltips (`shortcut.alt`, `shortcut.shift`).
- Known cost: while Mermaid draws off-screen, the browser logs "refused to apply inline style" CSP
  messages; the drawing is unaffected.

## Amendments

- 2026-11-27: the open points here were answered ("All recommendations.",
  docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md):
  remote images get "Load image from <host>"; `|` gives every wiki link its text, not only embeds;
  `|300` stays alt text; elkjs is turned down; Mod+K in a note's text is confirmed.
