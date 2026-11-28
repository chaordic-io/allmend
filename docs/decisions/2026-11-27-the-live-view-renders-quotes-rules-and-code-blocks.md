---
title: 'The live view renders quotes, rules and code blocks'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.64, R-3.6.50, R-3.6.51, R-3.6.53]
tests:
  - app/src/shell/editor/formatting.test.ts
  - app/src/shell/editor/specs.test.ts
  - app/src/shell/editor/codeBlock.test.ts
  - app/src/test/e2e/editorBlocks.e2e.ts
  - crates/vault-core/src/format/tests.rs
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, testing the editor (2026-11-27):

- "for the editor bar, the cursor ends up in front of, not after the formatting that it sets for
  headers, bullet points, and possibly other things."
- "for numbered lists, after pressing enter, they are rendered as just bullet points."
- "Quotes are also not rendered at all."
- "Code also does not particularly render. It just looks like a slightly different font."
- "it required triple tick, at the moment the code only inserts double, and only the first two. We
  should create both opening and ending in full, and if possible in the graphical view, give a
  dropdown of what language we are doing, from the supported ones."

## Decision

- **Cursor after a line format (R-3.6.50).** Root cause: the toolbar's line formats (headings,
  lists, task, quote) and Tab/Shift+Tab returned only their changes, and CodeMirror maps a position
  in front of text inserted at it, so a cursor at a line's start stayed before the new `# ` or `- `.
  The edits now map the selection themselves: a marker put in, replaced or taken away at or around
  a selection end leaves that end where the line's text now starts; elsewhere it moves with the text.
- **Numbered items (R-3.6.51).** Root cause: Enter already continued `1.` with `2. ` (and `1)` with
  `2)`); the live view drew every list marker that is not a task's as a bullet. A numbered item's
  marker now shows as written (`1.`, `2)`), styled; only `-`, `*`, `+` become a dot.
- **Quotes and thematic breaks (R-3.1.64, R-3.6.53).** The core's parse now reports each block quote
  (lazy continuation lines included; a nested quote is its own block) and each thematic break as a
  line-aligned block. The live view draws each quoted line with a bar per level and muted text, the
  `>` markers (with the space after each) hidden off the cursor's lines; a rule is drawn as a line,
  its `---` hidden off the cursor's line. A conflict callout is a quote like any other in the text;
  its card above the editor is unchanged.
- **Code (R-3.6.50, R-3.6.53).** Inline code has a background, padding, rounded corners and the code
  font, its backticks hidden off the cursor's line (as before). A code block that is neither a query
  nor Mermaid is drawn off the cursor's lines as a block: background, code font, whitespace kept,
  long lines scroll sideways, highlighted for the info string's language by CodeMirror's language
  packages, each loaded only when a block in it is shown. A fenced block has a language picker in its
  corner (Plain text, the highlighted languages, Mermaid); a pick rewrites only the opening fence's
  info string, and the core's parse decides what the block is (Mermaid makes it a diagram).
- **Code block button.** The toolbar's Code becomes "Inline code" (single backticks, cursor inside
  when nothing is selected; it was never meant to make a block, which is why it gave two backticks).
  A new "Code block" (Mod+Alt+C) puts in a whole fenced block, cursor on its empty line, or wraps the
  selected lines; in a fenced block it takes the fences away. Enter at the end of an opening fence
  that has no closing one (with or without a language, nothing written after it) puts the closing
  fence in, cursor on the line between. Typing ``` gives exactly three backticks (no auto-close).

## Alternatives turned down

- Detecting quotes in the UI from the `>` markers alone: lazy continuation lines have no marker, and
  the UI never reads markdown (E12); the core reports the blocks instead.
- Tables: the core parses no tables today (pulldown-cmark's table extension is off), so the live view
  draws none. Turning tables on changes what the vault format reads and is its own decision.
- Keeping code blocks as styled lines only: CodeMirror lines wrap, so a block can't scroll sideways
  or keep long lines as written; a block widget (as diagrams have) does, with the text editable on
  the cursor's lines.
- `@codemirror/language-data` (every language, by name): it pulls in about a hundred legacy modes;
  the fifteen languages offered are each a direct, exactly pinned dependency instead.

## Conventions taken during the build

- Languages highlighted: JavaScript, TypeScript (and JSX/TSX), JSON, Python, Rust, CSS, HTML, XML,
  SQL, YAML, Go, Java, C/C++, shell (bash, sh, zsh), by the info string's first word, with common
  aliases (`js`, `ts`, `py`, `rs`, `yml`, `c++`). Language names in the picker are the languages'
  own, the same in every locale.
- Dependencies (supply chain, E6): `@codemirror/language`, `@lezer/highlight`, `@lezer/common`, the
  twelve `@codemirror/lang-*` packages and `@codemirror/legacy-modes` (shell only), exact pins, all
  MIT, by the CodeMirror maintainer, no install scripts, `npm audit` clean. Three parsers they pull
  in had releases under a week old (2026-11-25), so `overrides` holds them at the previous release
  until the cool-off has passed: `@lezer/java` 1.1.5, `@lezer/javascript` 1.5.6, `@lezer/python`
  1.1.19 (docs/decisions/2026-11-25-app-ui-libraries-and-version-policy-react-intl-own-router-on.md).
  Each language is a separate chunk, loaded when a block in it is shown.
- Mod+Alt+C for Code block: free in the app's keymap and the editor's; Mod+Alt+1/2/3 are headings.
- Colours: a `--code-bg` token and token colours for both themes, each at least 4.5:1 on it.
