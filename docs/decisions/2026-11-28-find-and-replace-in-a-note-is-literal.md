---
title: 'Find and replace in a note is literal'
date: 2026-11-28
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]
tests: ["app/src/shell/editor/findPanel.test.tsx: finds and writes backslashes as typed, never as escapes (R-3.6.56)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question app-ui-editor#2: the find bar (R-3.6.56) used CodeMirror's default reading of
`\n`, `\t`, `\r` and `\\` as escapes in both the search and the replacement, so replacing with
`C:\temp\new` wrote a tab and a line break into the note. Asked with three options; answer "a"
(product owner, 2026-11-28).

## Decision

What is typed in the find and replace fields is found and written exactly (`literal: true`); a line
break cannot be searched for.

## Alternatives turned down

- Keep escapes and document them: silently alters Windows paths, LaTeX and code in notes.
- Literal by default plus an option for line breaks: no need shown yet.
