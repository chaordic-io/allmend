---
title: Lossless markdown parsing with pulldown-cmark offsets and a hand-written task-line parser
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [format]
spec: ["3.1"]
tests: [crates/vault-core/tests/format/props.rs, crates/vault-core/tests/format/golden.rs, crates/vault-core/src/format/tests.rs]
superseded-by:
---

## Trigger

Phase 1 step 2 (docs/proposals/local-core.md §3.2, §6): build `vault-core::format`, the only markdown
parser and writer in the product (E12), with minimal writes ("parse then write changes nothing";
"editing one task changes only that task's lines"). The proposal left the parsing approach to be
decided in this step.

## Decision

- **Block structure from pulldown-cmark's offset iterator** (`Parser::new_ext(body,
  Options::empty()).into_offset_iter()`, plain CommonMark, no extensions): headings, fenced and
  indented code blocks, list items and their nesting, markdown links and images (including reference
  links and autolinks), inline code and HTML. Nothing is re-serialised: every element keeps its byte
  span in the original text.
- **Hand-written parsers** for what CommonMark does not know or what must be exact to the byte: the
  frontmatter fence (YAML read with `yaml-rust2` for values; key line spans found by a line scan), the
  task line (marker, checkbox, `@key(value)` tokens, title), wiki links (`[[...]]`, `![[...]]`,
  `[[@id]]`) and `#tags`, scanned over the source bytes of contiguous text events, so code spans,
  code blocks, HTML and link destinations are excluded by construction.
- **Writes are span edits only** (`Edit { range, replacement }` applied by `apply_edits` to the
  original text). Token and status edits rewrite one task line; frontmatter edits rewrite one key's
  lines or insert one line. `render_task_line` produces the canonical form for new lines and lint fixes.
- **pulldown-cmark spans are normalised, not trusted blindly** (verified while building): an item's
  range can start before its marker (at the previous line's terminator when a tab is partly consumed
  as indentation, or inside the indentation), and it includes trailing blank lines. The parser moves
  the start to the first non-blank byte and trims trailing blank lines. Escaped characters' text
  events start after the backslash, so "is the previous byte whitespace" checks are done on the
  source, not the event text.
- Rules: docs/SPEC.md R-3.1.4 to R-3.1.26 and R-3.1.31.

## Alternatives turned down

- **comrak (or any full CommonMark AST) with re-serialisation:** re-serialising reformats untouched
  text (list markers, emphasis style, spacing, escapes), which breaks minimal writes (E12, CLAUDE.md
  "Minimal writes") and would make every app write a whole-file diff.
- **A tree-sitter markdown grammar:** precise spans, but a C dependency (awkward for the WASM build)
  and a second grammar to keep in step with the CommonMark behaviour of the UI editor; pulldown-cmark's
  offsets are enough once normalised.
- **A fully hand-written block parser:** CommonMark's list, lazy-continuation and code-block rules are
  intricate; re-implementing them would drift from what users' other editors show. Only the line-level
  syntax that is ours (tasks, tokens, wiki links, tags) is hand-written.
- **pulldown-cmark's own `ENABLE_WIKILINKS` and `ENABLE_TASKLISTS`:** its wiki-link support follows
  Obsidian's `|alias` form and knows nothing of `[[@id]]` or embeds as we define them (no Obsidian
  compatibility, docs/decisions/2026-11-25-no-obsidian-compatibility.md), and its task list marker does
  not know `[-]` (cancelled).

## Conventions taken during the build

- Line terminators are LF, CRLF or a lone CR (CommonMark's set); spans of a line exclude the terminator.
- Byte offsets are UTF-8; the JSON shape uses them as is (a JavaScript client converts to UTF-16).
- A task's marker must be the first non-blank text on its line: items inside block quotes and items
  that start on their parent bullet's line (`- - [ ] x`) are not tasks.
- `ParsedNote` owns its source text so write helpers can be methods on it; the source and line table
  are not serialised.
