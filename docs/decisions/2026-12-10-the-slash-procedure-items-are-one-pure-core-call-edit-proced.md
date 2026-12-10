---
title: 'The slash procedure items are one pure core call edit_procedure; blocks never adopt a list''s items'
date: 2026-12-10
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.53, R-3.6.99, R-3.6.165]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/procedure_edit/tests.rs, crates/vault-core/fuzz/fuzz_targets/procedure_edit.rs, app/src-tauri/tests/core_bridge.rs, crates/vault-wasm/js/test/wasm.test.ts, app/src/shell/editor/slashMenu.test.ts, app/src/shell/editor/procedureSlash.test.tsx, app/src/shell/editor/ProcedureHelp.test.tsx, app/src/core/errors.test.ts, app/src/test/e2e/procedures.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Steps 5 and 6 of docs/proposals/procedure-guidance.md (§3.4), built from the product decision
2026-12-09-procedures-explain-themselves-an-empty-state-brief-a-worked- (idea 4: "/" items for
Decision, Section and Input in a procedure note; the owner: "I think 1-5 tbh", "Procedures: your
recommendations."). The proposal named the call as a convention (`editProcedure(text, line, op)`,
"as `editTable` gives a table's edit") and what each item writes; the shape of the answer, where a
block goes in a list, how `inputs:` is edited and how a refused name is told apart were left to
the build.

## Decision

- **One pure core call, several replacements.** `session::edit_procedure(text, line, op)` returns
  `{ changes: [{ span, insert }], selection }`: byte spans into the text, in order and apart, and
  the selection in the edited text. A Decision touches two places (the cursor and the note's end)
  and an Input two (the frontmatter and the cursor), so one replacement over everything between
  would rewrite lines it does not change; several apart keep the writes minimal and are still one
  CodeMirror transaction (one undo, `isolateHistory`). The app converts the spans with
  `OffsetMap` as it does a table edit's.
- **Verify, then answer.** Every edit is applied and parsed again before it is returned: the note
  is still a procedure, the inserted parts read back as asked, and it has no per-note problem it
  did not have (the same `lint::procedure_problems`). Anything else is refused (`invalid`), so a
  note with odd structure gets nothing rather than something half-right; the app says "Couldn't add
  that here" in the note's live region.
- **A block never adopts a list's items.** On a list item it goes after the whole item (never
  between a step and its subtasks, which would make them the decision's options); just above a
  deeper list it takes that list's indentation; a Section's empty step joins a following list;
  after a setext heading's text it goes after the underline. A blank line follows a block when
  the next line would read on into it.
- **`inputs:` keeps its shape.** A flow list gains `, name` before its `]` (a trailing comment
  kept), a block list one more `- name` at its items' indentation, one name or an empty key
  becomes `[old, name]` / `[name]`, a missing key is added before the closing fence; the name
  plain where YAML reads it back so, else JSON-quoted (JSON's double quotes are YAML's). Each try
  is checked (the list reads back as before plus the name, every other field unchanged); the
  last resort writes the entry again as a flow list. A mapping is refused.
- **A refused name says why.** The refusal `inputName { reason }` (`empty`, `character`,
  `variable`, `inputs`, `unwritable`) with field `name`, so the Input field words it from the
  catalogue (R-3.10.3), never from the core's English.
- **Names are the cheat sheet's.** The menu items use `procedure.helpDecision`, `helpSection` and
  `helpInput`, so the menu and "Type / for Decision, Section and Input." name them alike (a test
  per locale).

## Alternatives turned down

- **One replacement from the cursor to the end** (the `TableEdit` shape): rewrites every line in
  between; turned down for minimal writes.
- **The app writes the text** (string templates): format knowledge and YAML in the UI, against
  "one implementation of the format" (also turned down in the proposal, §4).
- **Insert right after the cursor's line, whatever it is** (as Diagram does): on a step with
  subtasks the subtasks became the new decision's options and the note gained a broken option;
  the property test found it.
- **Trust the edit without re-parsing**: generated notes with lazy continuations, setext headings
  and indented lines broke headings or adopted items; the check refuses those.
- **Always rewrite `inputs:` from its parsed value**: loses comments, quoting and block layout.

## Tried and abandoned

- A first version of the property test matched lines greedily and miscounted; it now counts lost
  lines by longest common subsequence.

## Conventions taken during the build

- `- [ ] …` (the ellipsis character) is the new section's step, as the proposal wrote it, not a
  catalogue word.
- The Decision's labels (`Question?`, `Yes`, `No`, `New section`) are catalogue keys of their own
  (`slash.decision*`), passed in by the app.
- An Input whose name `inputs:` has already writes `{{…}}` as `inputs:` spells it.
- The core takes the cursor's column in UTF-8 bytes (`column`), the app converting with
  `OffsetMap.toByte`.
- A text typed while the core answered is asked again (up to three times) rather than applied to
  stale positions.
