---
title: Promoted note names replace link syntax
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.53]                  # the docs/SPEC.md section(s)
tests: [ops::tests::r_3_1_53_promoted_file_names_keep_the_link_resolvable]                  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 10 (2026-11-27): "Promoting a task whose title contains `#`, `[` or `]` produces a link
that does not resolve": `Release #1 checklist` became `[[Release #1 checklist]]`, read as heading `1
checklist` of note `Release`; `Buy [milk]` gave `[[Buy [milk]]]`. Also a name no file can have fell
back to `Note k.md` in the vault root. Answer: "Take the recommendation" (product owner, 2026-11-27):
"Replace those characters with - in the file name only; amend R-3.1.53." 

## Decision

When promoting a task to a note without a given path, `#`, `[` and `]` in the title are replaced by
`-` in the new note's file name, in addition to the unportable characters; the note's `# ` title keeps
them. A name no file can have (a reserved name, too long) falls back to `Note 1.md`, `Note 2.md`, … in
the task's folder, not the vault root.

## Alternatives turned down

- Keep `#`, `[`, `]` in the file name (the link breaks).
- Keep the file name and write a markdown link with a percent-encoded path instead of a wiki link:
  departs from the `[[name]]` form 06 describes.

## Conventions taken during the build

- `^` is left as is (the accepted answer names `#`, `[` and `]` only).
- `vault project new` keeps its own naming (R-3.3.58): the answer covers promotion only.
