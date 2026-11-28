---
title: 'The parse reports a code block''s code, not only its span'
date: 2026-11-27
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.58, R-3.1.9, R-3.6.53]
tests: [crates/vault-core/src/format/tests.rs r_3_6_53_code_is_reported_without_its_lines_container_prefixes, app/src/shell/editor/codeBlock.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

A review finding: the live view's code block widget showed indentation and `>` markers on the
second and later lines of indented, quoted and list-nested blocks. The UI sliced the source text by
the block's `content_span`, which runs from the first line's code to the last line's end and so
holds the container prefixes of every line after the first. The UI must not strip them itself
(one implementation of the format; E12).

## Decision

Each `CodeBlock` in the parse carries `code`: the text pulldown-cmark emits for the block (its Text
events concatenated), without the later lines' indentation, `>` markers or list indentation, line
breaks as `\n`. The editor's code block and Mermaid widgets and the print view read it; a query
block's `query` is the same text, so a quoted query block's query reads without its markers.
`content_span` stays as it was for the editors that place marks in the source.

## Alternatives turned down

- One content span per line on each code block: the UI would still join the lines and decide how
  line breaks read, and a tab partly consumed as indentation has no source span of its own.
- Stripping the prefixes in the UI from `quote_markers` and the list items' columns: that is
  reading markdown outside the core.
