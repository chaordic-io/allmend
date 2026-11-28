---
title: '`or` in search is a ranked OR of words'
date: 2026-11-28
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [queries]              # one or two of the spec's areas, e.g. invoicing
spec: ["3.2"]
tests: [crates/vault-core/src/search/tests.rs, crates/vault-core/src/search/plan.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question vault-core-query-index#2: the query language reads a lowercase `or` as an operator,
so `invoice or receipt` turned the whole search into an unranked substring filter (no stemming,
prefix, fuzzy or highlights), and `invoice or r` matched nearly every note. Asked with three options;
answer: "recommendations" (product owner, 2026-11-28).

## Decision

In ranked search (R-3.2.29), words joined by `or` (or in parentheses with it) are a ranked OR of
full text; query-language terms joined by `or` still filter, as in a view. A search for words only
never becomes a substring filter.

An `or` that mixes words with query-language terms or a negation (`(invoice or #work)`) filters
whole, as the same text does in a view: the most conservative reading, since it is what a saved
view of that text matches and needs no new combination of ranking and filtering (assumed
2026-11-28 by the building agent, not confirmed; SPEC R-3.2.29).

## Alternatives turned down

- `or` as a plain word in search: search and saved views would read the same text differently.
- Keeping the substring filter: unranked, and matches nearly everything while typing.

## Confirmed later

- An `or` that mixes words with query-language terms or a negation (`(invoice or #work)`,
  `invoice or -receipt`) filters as a whole, as the same text does in a saved view (product owner,
  2026-11-28: "For search, take your recommendations.").
