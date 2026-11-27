---
title: A rename keeps every link pointing at its note
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.49]                  # the docs/SPEC.md section(s)
tests: [ops::tests::r_3_1_49_a_rename_keeps_every_link_on_its_note]                  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 9 (2026-11-27): "Renaming a note can silently redirect links that pointed at another
note": with `b/plan.md` present, renaming `x/old.md` to `a/plan.md` made every `[[plan]]` resolve to
`a/plan.md`, because resolution by file name takes the first note in path order. Answer: "Take the
recommendation" (product owner, 2026-11-27): "Rewrite the affected links as part of the rename, so every
link keeps its target." 

## Decision

`rename_note_links` resolves every wiki link before the rename and checks what its (possibly
rewritten) target resolves to in the vault as it will be after it. A link that would then resolve to
another note than before (the renamed note at its new path, or the note it pointed at) gets the
path of the note it pointed at, keeping a written `.md` suffix, the heading part and the embed `!`.
This covers links the new name, path or title captures from another note, and links by title that
the renamed note would lose to another note with the same title. All edits are line-local, in the
same change as the rename.

## Alternatives turned down

- Leave the captured links (they silently point at the renamed note).
- Leave them and return a warning per captured link: the user would still have to fix each by hand.
- Refuse a rename that would capture links: blocks ordinary renames.

## Conventions taken during the build

- Links that resolved to nothing before the rename are left alone, even if they resolve to the
  renamed note afterwards (they had no target to keep).
