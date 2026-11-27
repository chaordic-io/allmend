---
title: A leading byte order mark is invisible
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.4]                  # the docs/SPEC.md section(s)
tests: [format::lines::tests::r_3_1_4_a_byte_order_mark_is_not_part_of_the_first_line, format::tests::r_3_1_4_a_byte_order_mark_is_invisible]                  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 11 (2026-11-27): "A UTF-8 byte order mark hides the first line's heading or task":
without frontmatter, `\u{FEFF}# Plan` got the file stem as its title and `\u{FEFF}- [ ] Buy milk` was not
a task. Answer: "Take the recommendation" (product owner, 2026-11-27): "Treat a leading BOM as
invisible; state it in R-3.1.4." 

## Decision

A UTF-8 byte order mark at the very start of a file is not part of the first line: the line table
starts the first line after it, the body is parsed after it, and frontmatter detection reads the
first line the same way. Edits of the first line keep the BOM; a BOM anywhere else is text.

## Alternatives turned down

- Keep the BOM as part of the first line (its heading or task is not recognised).
