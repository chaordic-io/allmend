---
title: 'The overwrite fallback range takes the writer''s own changes out by undoing each with the 3-way merge'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [history]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.81, R-3.10.32]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/tests/overwrites.rs, crates/vault-core/src/history/overwrite.rs] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: review-answers-2026-12-21/04 # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Review question Q15 (docs/proposals/review-answers-2026-12-21.md), answered by the owner on
2026-12-21 (docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md): "confirm
and restore only the flagged changes' own edits, so a writer's removal of its own text never confirms
a flag and Restore never brings it back". The chosen option reads "merge each flagged change's
before -> after (or base -> theirs with the writer's own later edits taken out)".

`own_edit` (crates/vault-core/src/history/overwrite.rs) already merged the flagged changes' own edits
apart. Where that merge would have to choose (an in-between change edited the lines a later flagged
change edited), it fell back to the whole range, base to the write's before-version, which still
replayed the writer's own in-between changes: Restore brought back text the writer had removed.

## Decision

The fallback is the whole range with the writer's own in-between changes taken out
(`without_writers_own`): each change of the writer's after the earliest flagged one, newest first, is
undone on the write's before-version with the 3-way merge (`merge3(after, before, text)`). An undo that
would have to choose (a conflict callout or a winner rule: a flagged change built on that change's
lines) is skipped, so that change stays in and nothing of the other author's is lost (E13). Changes of
other actors in between are left as they are. The same pair feeds the confirming merge, Restore and
the feed's `restored`.

## Alternatives turned down

- Keep the whole range as the fallback: contradicts the owner's answer to Q15 (Restore would still
  bring back the writer's removed text in this case).
- Drop the flag (or refuse Restore) when the own edits cannot be told apart: hides a real overwrite
  of the other author's text.
- Keep a conflict callout inside the "own" text: the callout would be written into the note by Restore
  although no edit of the note's current text clashed.
- Undo a writer's change even when the undo has to choose, taking the merge's pick: could drop the
  other author's edit built on that line, breaking "never lose an edit".
