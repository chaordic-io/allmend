---
title: All vaults lists merge by the first vault's view and keep other vaults' tasks
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.30, R-3.6.31, 06-ux "All vaults"]
tests:
  - crates/vault-core/src/session/merge.rs the_first_vault_s_view_decides_also_without_rows
  - crates/vault-core/src/session/merge.rs a_vault_whose_query_fails_is_listed_beside_the_others_tasks
  - crates/vault-core/src/session/merge.rs task_results_without_a_parsed_query_answer_as_the_first_vault
  - crates/vault-core/src/session/merge.rs merged_rows_are_every_row_once_in_group_order
  - crates/vault-core/src/session/tests.rs (merged Upcoming and By project across two vaults; each answer's group)
  - app/src-tauri/tests/core_bridge.rs r_3_6_31_a_failing_vault_is_listed_beside_the_others_tasks
  - crates/vault-wasm/js/test/wasm.test.ts "merges open vaults' answers with the core's rules"
  - app/src/core/wasm.test.ts "R-3.6.31: names each vault whose query fails, with the others' tasks"
  - app/src/shell/views/TaskSection.test.tsx
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Two review questions, answered by the product owner on 2026-11-27 ("In the report doc, I answered
all questions"):

- Q6, "How 'All vaults' task lists are merged: order and one failing vault": "With Personal and Team
  open, Today across 'All vaults' lists all of Personal's tasks, then all of Team's … And if Team's
  views/Today.md has a query that doesn't parse, … that error [is returned] for the whole list, so
  Personal's tasks disappear too." Answer: "Take the recommendation": merge by the view's sort (due,
  then priority), and show a failing vault's error next to the other vaults' tasks.
- Q45, "Merged multi-vault list takes its grouping and sort from whichever vault happens to return
  rows first": headings came and went with the data. Answer: "Take the recommendation": the first
  mounted vault's view definition decides, whether or not it has rows.

## Decision

- `merge::task_results` takes each vault's answer with its id, in mount order. The first vault whose
  query parsed gives the `sort:` keys and the `group:` for the whole list, whether or not it has
  rows; every row gets that group, and the rows are ordered by the core's one comparison (group,
  then sort keys). Each vault's `TaskQueryResult` now carries its `group`, so an empty answer can
  still decide.
- A vault whose query didn't parse is listed in the merged result's `failed` (`{ vault, error }`),
  and the other vaults' tasks are listed. The UI names it above the list ("In Team, this query
  doesn't work: …", new catalogue key `query.failedIn` in all twelve locales). When no vault's
  query parses, the answer is the first vault's error, as for one vault.
- A failure of a vault's session itself (an `ApiError`, which `query_tasks` never returns today)
  still fails the whole list: it is not a broken view, and the web client can't carry it.
- The desktop shell and the web build both call the same merge (vault-wasm's `mergeTaskResults`
  now takes `[{ vault, result }]`).

## Alternatives turned down

- Concatenate per vault, first error wins (the old behaviour): an overdue p1 task in the second
  vault came after every task of the first, and one broken view hid every vault's tasks.
- The first vault that returns rows decides the grouping (the behaviour before this change): the
  headings appeared and disappeared depending on which vault had matching tasks.
- The built-in definition decides, a vault's override applying only to its own list: ignores the
  user's own edit to their first vault's view.
- Rows keep their own vault's grouping and the list is split by vault when definitions differ:
  brings back the per-vault split the merge exists to avoid.

## Conventions taken during the build

- If the first mounted vault's query does not parse, the next vault whose query parses decides.
