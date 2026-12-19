---
title: 'Upcoming shows every day from today, days without tasks too'
date: 2026-12-18
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.30, R-3.6.44, R-3.6.46]
tests: [app/src/shell/tasks/groups.test.ts, app/src/shell/tasks/TaskEditing.test.tsx, app/src/shell/tasks/TaskList.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-18: "the plus sign to add a new task for a date is quite small. I
shouldn't be huge, but currently barely perceptible when hovering over the date." And: "it would be
good to have empty dates also shown, so tasks can be moved to them or added to them, and the view is
less stress inducing/see the gaps between days. When we get to our last task, additional days should
only scroll into view as needed, so we don't create infinite dates."

Asked how the "+" should look, which lists show empty days and how long gaps show, the owner chose
the recommended options, the "+" at 15 px: "Probably as recommended, but maybe 15px? It only needs
to be slightly bigger."

## Decision

- **The "+" of a group heading** (R-3.6.44) is 15 px, in the accent colour, with a soft background
  under the pointer. It shows while the pointer is on its heading's line (the heading spans the
  list), on keyboard focus, and always on touch screens. First built faint on every heading; the
  owner, 2026-12-19, after seeing it: "it's probably better if it only appears when mouse is inline
  with the date/section. But size is good."
- **Upcoming in To do heads every day from today**, days without tasks too (R-3.6.30): Today,
  Tomorrow and each later day up to the last day with tasks, then a week more. Each time the end of
  the list comes into view (or within a screen of it), a week more is added, so there are never
  endless days. Days without tasks sit closer together than days with tasks. Each takes a dropped
  task (R-3.6.46) and offers its "+" (R-3.6.44). Overdue stays one heading on top.
- **Only Upcoming**, and only in To do: your own views grouped by date, Today, and Upcoming with Done
  or All show only days with tasks.
- **Every day, always**: long gaps are not folded; each empty day is its own small heading.
- An empty Upcoming still shows its empty state, not days.

## Alternatives turned down

- The "+" faint on every heading (built first, 2026-12-18): with a heading for every day, a column
  of faint "+"s; the owner chose hover on the heading's line instead.
- A "+ Add task" text under each day: more clutter on a list that now has many days.
- Empty days in every list grouped by due date: Upcoming is where a drop reschedules (R-3.6.46).
- Long runs of empty days folded into one line ("Nothing until Mon 8 June"): the owner chose every day.

## Conventions taken during the build

- Days without tasks reach at most a year (366 days) ahead of today: a task due later is headed
  without the days before it, and scrolling adds no days past that (assumed 2026-12-18, not
  confirmed, docs/assumptions/general.md#a9: it keeps a task due in 2099 from making tens of thousands of headings).
- With a "No due date" group in the list (a user's own Upcoming query), the week after the last task
  goes above it and no more days come, so scrolling down to it never pushes it away.
- A day's heading keeps its identity whether or not it has tasks, so an open "Add task" row under an
  empty day stays open when the new task arrives.
