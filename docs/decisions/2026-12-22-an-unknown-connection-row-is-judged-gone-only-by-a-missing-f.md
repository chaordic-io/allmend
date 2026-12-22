---
title: An unknown connection row is judged gone only by a missing file or the server name absent from it
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.77]             # the docs/SPEC.md section(s)
tests: [app/src-tauri/src/connect/engine_tests.rs] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: review-answers-2026-12-21/07 # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Q21 of docs/proposals/review-answers-2026-12-21.md, answered by the owner "Check, keep if unsure"
(decision 2026-12-21-the-owner-answers-the-21-open-review-questions): Disconnect of a record whose
row this build doesn't know must look at the other app's config first and drop the record only
when the other app no longer has the connection. How to look, without the row (its format, its
table, its remove command), is a technical choice.

## Decision

`unknown_row_gone` in `app/src-tauri/src/connect/engine.rs` says "gone" only when the record is a
file connection, its server name is made only of ASCII letters, digits, `-` and `_`, and either
the recorded file is missing (and isn't a dangling symbolic link) or its bytes don't contain the
server name anywhere. Every other case is unsure and keeps the record (`unknown`). `state()`
lists such a record as `gone`; `disconnect()` returns `Gone` and drops it. The other app's file is
never written.

## Alternatives turned down

- Guess the format from the file's extension and look the name up as a key anywhere in the parsed
  tree: more code for the same answer in practice, and a wrong guess (a JSON5 or commented file)
  would read as "not there" and drop a record that is still needed.
- Run a command to list the other app's servers: the row's command is exactly what this build
  doesn't know.
- Always keep the record (the behaviour after review question app-shell#4): it never looks, which
  the owner's answer asks for.
- Treat a dangling link as a missing file: a dotfiles folder not mounted just now would drop the
  record.
