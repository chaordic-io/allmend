---
title: 'Task lists are an ARIA tree and the index keeps each note''s task tree'
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, query]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.32, R-3.6.14, R-3.6.67, R-3.10.28]
tests: [crates/vault-core/src/index/tests.rs, app/src/shell/tasks/tree.test.ts, app/src/shell/tasks/Subtasks.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/agent-collaboration.md build step 1 (nested subtasks in lists, accepted by the
product owner 2026-11-27): "shown under their parent, indented, slightly smaller"; the brief asked
for "the list is a tree for screen readers (aria-level/aria-expanded or an equivalent the existing
list pattern supports)" and for "a list of thousands of tasks with deep nesting renders without
quadratic work".

## Decision

- **Task lists are `role="tree"` with `treeitem` rows**, flat in the DOM (the rows stay one
  virtualised run, R-3.6.14), each with `aria-level`, `aria-posinset`/`aria-setsize` among its
  siblings and, on a parent, `aria-expanded`; `aria-activedescendant` and the list's keys stay as
  they were, Left and Right working the tree as the WAI-ARIA tree pattern does. Group headings
  stay `presentation`. Every list is a tree, nested or not, so a list does not change role when a
  filter brings a parent in.
- **The index keeps each note's task tree** (depth, direct subtasks, closed-subtask count per
  task) in its derived tables, worked out in one pass when the note is indexed and dropped with
  it, never in the cache (the cache keeps only file records, R-3.2.27). A query hit or row reads
  its parent, depth, subtasks and progress in constant time.
- **The app builds the shown tree in one pass** over the core's rows (`shell/tasks/tree.ts`): a
  row nests under its parent when the parent is in the list and in the same group, depth first
  with an explicit stack (no recursion), folded parents' rows left out.

## Alternatives turned down

- Keeping `listbox`/`option`: `aria-level` and `aria-expanded` are not supported on `option`,
  so screen readers would not hear the nesting.
- `treegrid`: the rows have no columns a user moves between; it adds grid keys the list does not
  have.
- Nesting the DOM (`role="group"` per parent): the virtualised list renders runs of a flat list;
  nested groups would break it, and ARIA allows a flat tree with `aria-level`.
- Working the tree out per query by walking parents and subtrees: a chain of N nested tasks costs
  N² for a list that shows them all.
- Storing the tree in the cache's records: it changes the cache layout for data the records
  already imply.
