---
title: 'The task query takes a limit, used by the blocker search'
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, queries]          # one or two of the spec's areas, e.g. invoicing
spec: ["R-3.6.69"]           # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/session/tests/blockers.rs r_3_6_69_the_blocker_search_asks_for_at_most_its_matches", "app/src/shell/tasks/Blockers.test.tsx"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding app-ui-tasks#3: each keystroke in "Add blocker…" sent every matching open task of
the vault over the bridge (in a 50,000-task vault, R-3.2.28, nearly all of them for one letter),
only for the panel to show 20.

## Decision

`TaskQuery`'s `query` kind takes an optional `limit` (`session::api::TaskQuery::Query`, types.ts
`TaskQuery`): at most that many tasks, the first in the query's order, per vault; left out, every
match, as before. The blocker search asks for its 20 matches plus the task itself and its blockers
(which it leaves out), once the typing has paused (`useSettled`, `SEARCH_DELAY_MS`, as Quick open
does), and offers only the answer for the text now in the field. The rows past the limit are
never built.

## Alternatives turned down

- Debounce only: a one-letter query would still send the whole vault's open tasks.
- Skipping short input: that changes what the user sees (no matches for one letter), a product
  choice nobody made.
- A `limit` as a new argument of `queryTasks`: every bridge (Tauri, WASM) and fake would change;
  on the query it passes through them as it is.
