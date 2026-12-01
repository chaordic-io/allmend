---
title: 'A decision''s completion and its branch are composed by a line diff in ops, so every entry point continues runs'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.3", "3.10"] # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/ops/procedure/tests.rs, crates/vault-core/src/lint/tests.rs, crates/vault-mcp/tests/mcp.rs, crates/vault-cli/tests/cli.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

R-3.1.79 needs the completion of a run's decision (its status, `@done`, maybe the ticked option
and the Outcome) and the branch it adds (new lines after it, `@continued` on the option, the
followers' `@blocked-by` moved) written as one change, so one undo takes both back. The app, MCP and
the CLI each call `ops::complete` directly, and `lint --fix` rewrites lines in the same note it may
continue.

## Decision

- `ops::then(set, first, second)` applies `first`'s edits, builds the vault as it leaves it, runs
  `second` there, and returns one outcome whose edits per note are the line diff from the note's
  text to its text after both (`format::line_edits`, Myers over lines): only changed lines are
  rewritten, a stretch that replaces CRLF lines keeps their endings, insertions are left to
  `adopt_line_endings`. When `second` changes nothing, `first` is returned untouched, so every
  operation that is not about a run keeps its own edits byte for byte.
- `ops::complete` continues a run itself (only when the task is in a run), so every entry point
  gets it; `ops::decide` ticks the option and then completes, through `then`; `lint::fix` composes
  its canonical rewrites with `continue_pending`.

## Alternatives turned down

- Mapping the second op's offsets back onto the original text: fails when both touch one line (the
  option is ticked and marked `@continued` in one change).
- Continuing the run in the session only: MCP and the CLI call the ops directly and would not
  continue runs.
- Two changes (complete, then expand): one undo would leave a half-continued run.
