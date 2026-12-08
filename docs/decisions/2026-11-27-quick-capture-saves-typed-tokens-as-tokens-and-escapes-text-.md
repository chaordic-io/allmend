---
title: Quick capture saves typed tokens as tokens and escapes text turned back into plain text
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [capture]              # one or two of the spec's areas, e.g. invoicing
spec: ["3.7", "3.10"]        # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/capture/tests.rs: typed_tokens_are_saved_as_tokens_and_clicked_text_is_escaped, a_typed_token_sets_its_field_so_phrases_for_it_stay_text, a_saved_capture_reads_back_as_saved, a_typed_token_the_writer_refuses_is_saved_as_title_text, a_shortcut_inside_a_typed_token_value_is_not_a_shortcut", "crates/vault-core/src/session/tests.rs: a_capture_with_typed_tokens_or_clicked_text_saves", "crates/vault-core/src/ops/tests.rs: r_3_1_43_a_key_given_twice_gets_a_token_for_each_value"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 17 (vault-core capture): "Some capture titles contain vault tokens, and
create_task then rejects them, so the save fails." The capture title kept vault-syntax text
("Plan @due(next week) p2" gives the title "Plan @due(next week)"; "Review PR @due"; an `@sam` chip
clicked back into text), and `ops::create_task` refuses any title that parses with tokens
(`InvalidTitle`), so `Session::capture` and the MCP `capture` tool failed for inputs the capture
spec says to keep. The product owner answered "Take the recommendation" on 2026-11-27: "Pass typed
tokens through as tokens; escape only text you turned back into plain text."

## Decision

On save (`Capture::to_new_task`), the capture's text outside the chips is read as a task line's
text, the way the format reads it (R-3.1.13, R-3.1.14): tokens typed in the vault syntax
(`@due(next week)`, the flag `@due`, unknown `@x(1)`) become tokens on the saved line, in their
order, before the recognised fields; the title is the rest. Text the user turned back into plain
text (an ignored span) that would read as a token is escaped (`\@sam`) so it reads back as title
text; other turned-back text ("tomorrow") is saved as typed. A token typed for a single-valued field
(`@start`, `@due`, `@every`, `@p`) sets that field, so a phrase for the same field stays text, and
a lone time is not placed against it. The preview's title is unchanged (it keeps the input's
text). R-3.7.14, R-3.10.8 (and R-3.7.2's pointer); docs/spec/06-ux.md "Quick capture".

## Alternatives turned down

- Keep the text in the title and let the save fail with `InvalidTitle` (current): a capture the
  spec says to keep cannot be saved, and clicking an @-chip back breaks a capture that saved.
- Escape every `@` construct in the title (`\@due(next week)`): the saved line shows what was
  typed, but a token the user typed on purpose would never be one, against 06 "what you type is
  what agents see".
- Reject at preview time with a message: the user loses the capture for typing the vault's own
  syntax.

## Conventions taken during the build

- A typed single-valued token wins over a phrase for the same field whichever comes first
  (assumed 2026-11-27, confirmed by the owner 2026-12-08): R-3.7.10's "first phrase wins" is about phrases; a typed
  token is the explicit form, and saving both would write two tokens for one field.
- Typed tokens are passed through as the MCP `create_task` tool already does, including `@id`.
- `ops::create_task` now gives a key listed more than once a token for each value (it replaced
  the first one before, so a capture with two reminders saved one); found while building this.
