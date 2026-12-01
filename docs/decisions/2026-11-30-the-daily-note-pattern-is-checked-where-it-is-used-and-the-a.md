---
title: The daily note pattern is checked where it is used, and the agent guide names its key
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [notes]                # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.74, R-3.3.98, R-3.1.54]
tests:
  - crates/vault-core/src/vault/config.rs (r_3_1_74_an_invalid_daily_note_pattern_says_why, daily_props)
  - crates/vault-core/src/lint/tests.rs (r_3_1_74_lint_reports_a_daily_note_pattern_that_names_no_note)
  - crates/vault-core/src/session/tests/files.rs (r_3_3_98_open_daily_note_follows_the_pattern_and_refuses_a_bad_one)
  - crates/vault-cli/tests/cli.rs (r_3_1_74_lint_and_daily_report_a_bad_daily_note_pattern)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The notes round's step 3, today's note (docs/proposals/notes-round.md §3.2). `daily_note` was a
config key with a default that nothing used: no code expanded `{yyyy}`, the value was not
validated, a test accepted `journal/{yyyy}.md`, and the agent guide said "Daily notes live under
`daily/`" whatever the config said.

## Decision

- **Tokens:** `{yyyy}`, `{MM}`, `{dd}`; every other character literal; any other `{…}` (or a lone
  brace) refused; the result a portable `.md` path outside `.allmend/` (R-3.1.74). Single braces
  stay, so no existing `config.toml` changes.
- **Checked where it is used, not when the config is read:** `daily_note_path` refuses a bad
  pattern (`open_daily_note` is `invalid` with the field `daily_note`, the app words it), and
  `allmend lint` warns `daily-note-pattern` on `.allmend/config.toml` (`lint::lint_config`). A vault
  whose pattern was never used keeps opening.
- **The agent guide names the key and its default** (`daily_note`, by default
  `daily/{yyyy}-{MM}-{dd}.md`) and `allmend daily`, instead of one vault's value: the managed
  block of `AGENTS.md`, `allmend help agents` and the MCP resource are one static text for every
  vault (R-3.3.71, R-3.3.73).

## Alternatives turned down

- **Refusing a bad pattern when `config.toml` is read** (as other keys are, R-3.3.4): a vault
  with a pattern nobody had checked before would stop opening after the update (the proposal's
  "an invalid pattern is not an open error").
- **Generating the guide's line from each vault's pattern:** the block is versioned text that a
  newer app refreshes (R-3.3.72); a per-vault line would go stale on every config edit until the
  next guide version, and the full guide and the MCP resource have no vault to read it from.
- **Moving the pattern to `{{date}}`-style variables:** rewrites every existing config (proposal
  §4).
