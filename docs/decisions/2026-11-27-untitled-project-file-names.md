---
title: Untitled project file names
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.58]                  # the docs/SPEC.md section(s)
tests: [ops::project::tests::r_3_3_58_untitled_is_numbered_when_taken, vault-cli tests/cli.rs (project new)]                  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 25 (2026-11-27): "`vault project new` writes `projects/Untitled.md` for a title with no
portable characters", an English file name the same in every locale, settled nowhere. Answer: "Take the
recommendation" (product owner, 2026-11-27); accepted wording: "Keep Untitled.md (numbered when taken)
and record the rule in R-3.3.58." 

## Decision

A project title with no character a file name can use gives the file stem `Untitled` (the same in
every locale), then `Untitled 2`, `Untitled 3`, … when a note already has that path (ignoring letter
case) or, for a folder project, when that folder already holds a note. The heading keeps the title as
typed. Titles with a portable character are not numbered: an existing file is still exit code 1.

## Alternatives turned down

- Refuse such a title with exit code 1.
- Use the generated project key as the file stem.

## Conventions taken during the build

- A folder project's `Untitled` folder counts as taken when it holds any note, so the new project
  never takes in notes that were there before.
