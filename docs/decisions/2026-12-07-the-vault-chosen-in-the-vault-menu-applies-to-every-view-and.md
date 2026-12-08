---
title: The vault chosen in the vault menu applies to every view and is remembered
date: 2026-12-07
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.149, R-3.6.30, 06-ux "All vaults"] # the docs/SPEC.md section(s)
tests:
  - app/src/shell/VaultMenu.test.tsx
  - app/src/test/e2e/vaultMenu.e2e.ts "the chosen vault holds in every place, narrows the notes tree, and closes"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-07: "I like the touch in the vaults dropdown in the nav that I can
select between "all vaults" and a specific vault, however, when I move to a specific vault, then
click into the task bar, it pops to "all vaults". I think it should respect the selection the user
has made, while keeping the all vaults option. We should also be able to close a vault." And
later the same day: "On the notes view, it doesn't really obey the choice either, you can select,
but both vaults are still visible."

The vault in view was the Notes route's `?vault=` (review question app-ui#8), so any other place
lost it, and the notes tree listed every open vault whatever was chosen. The main session asked
for the recommended answers, built and marked assumed (the owner's standing instruction).

## Decision

SPEC R-3.6.149 ("The chosen vault"), R-3.6.30 and 06-ux "All vaults", marked `(assumed
2026-12-07, not confirmed)`.

- With several vaults open, the vault menu offers "All vaults" and each open vault. The choice is
  app-wide: it holds in every place until the user chooses again, and is kept per device
  (`vault-choice` in the webview's storage, as the theme and the sidebar's layout are).
- One vault chosen: the built-in Inbox, Today and Upcoming, the Projects page and the sidebar's
  projects, the Views page and the Notes tab (Today's note, Bookmarks, Recent, Procedures, the
  notes tree) show that vault only; the search page's Vault field starts at it. "All vaults"
  shows every open vault, as before (R-3.6.30, R-3.6.31 unchanged).
- Close “<name>” is offered for the chosen vault, or with "All vaults" one per open vault; closing
  is R-3.6.33's (no file touched, an editor's text saved first, the vault heads Open recent). A
  chosen vault no longer open gives way to "All vaults".

## Alternatives turned down

- The choice only in the Notes place (the old behaviour, `#/notes?vault=<id>`): lost on going to
  any other place, which is what the owner reported.
- A choice per place (each view remembering its own vault): the menu would read differently from
  place to place, and choosing would have to be repeated in each.

## Conventions taken during the build

- Opening an item of another open vault than the chosen one (a link, a search hit, another tab)
  makes its vault the chosen one, so the menu never contradicts what is shown; with "All vaults"
  chosen it stays. Choosing a vault while another vault's item is shown goes to the Notes place.
- A vault opened while one is chosen becomes the chosen one (it "comes into view", Q1 (a) of
  2026-12-03); with "All vaults" chosen, "All vaults" stays.
- The Changes feed, Agents, Conflicts, Insights and the sidebar's counts keep spanning every open
  vault: they call for attention, and hiding another vault's conflict could lose an edit's notice.
- Quick capture writes to the chosen vault, and with "All vaults" to the vault new things go to
  (the first open one). The build first kept the first vault always; the main session changed it
  before the commit: a task captured while another vault is chosen would not show in the Inbox in
  view, and would look lost (assumed 2026-12-07, confirmed by the owner 2026-12-08). The add-task row of a list narrowed to the chosen vault adds to that vault, as a
  list over one vault always did.
- With one vault open, choosing it shows its notes tree, as before.
- No new catalogue text: "All vaults" (`search.allVaults`) and "Close “<name>”" are the menu's
  existing words.

## Amended 2026-12-07 (review question app-ui#3)

Every action that makes something without a vault of its own (New project, Start procedure,
New procedure, New note from template, today's note, the Inbox's template tasks, quick capture)
writes to the chosen vault, else the first open one: one value, `AppState.target`, so the
callers can't drift apart. Before this, New project with Team chosen wrote to the first vault and
the address it opened switched the choice to it without asking. Turned down: only capture follows
the choice (the review's option 2); asking for a vault each time (option 3: a question on every
new thing). Assumed (recommended answer under the owner's standing instruction), not confirmed.
