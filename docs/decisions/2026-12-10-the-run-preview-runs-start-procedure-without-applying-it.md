---
title: The run preview runs start_procedure without applying it
date: 2026-12-10
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.54, R-3.6.118]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/tests/preview_run.rs, app/src-tauri/tests/core_bridge.rs, crates/vault-wasm/js/test/wasm.test.ts, app/src/core/tauri.test.ts, app/src/core/wasm.test.ts, app/src/shell/notes/procedures.test.tsx, app/src/test/e2e/procedures.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 7 of docs/proposals/procedure-guidance.md (§3.5), built from the product decision
2026-12-09-procedures-explain-themselves-an-empty-state-brief-a-worked- (idea 5: a run preview in
the "Start procedure" dialog; the owner: "I think 1-5 tbh", "Procedures: your recommendations.",
§Q5 (a)). The proposal named the read (`preview_run { procedure, inputs, target?, title? }`, "runs
`start_procedure` … without applying it") and its answer's shape; how it reads the run back, where
the ids come from, how branches are shown and how the app keeps up with typing were left to the
build.

## Decision

- **One code path.** `ops::preview_run` calls `start_procedure` itself on the vault's notes, applies
  the outcome to a copy of the target note's text, parses it and reads the run back from the task
  the outcome names. The preview is therefore what the start writes, never a second rendering of
  the procedure; a property test compares it with the run actually written for generated
  procedures and values, refusals included.
- **Ids from a generator of its own** (`SeededIdGen::new(0)`, still checked against the vault's
  ids): the preview shows no ids, and leaving the vault's generator alone keeps a preview from
  changing which ids the next real write gets (and tests seeded on it deterministic).
- **Branches as `continue_run` fills them:** every `##` section's steps go through `run_steps` with
  the run's `Inputs:` (the values given), its title and link, counted from today; options name their
  section as the procedure's heading spells it, so the app matches them by equality.
- **Titles as lists give them:** the task's title without tokens; links, tags and other markdown
  stay as written (shown as plain text in the dialog). Read as the proposal's "markup removed"
  (assumed 2026-12-10, not confirmed).
- **The app keeps up with typing** by asking 150 ms after the last change and taking only the
  answer to the newest request (a counter, not cancellation: the core's call can't be cancelled);
  the region has no live region; a refusal marks its field exactly as Start's does.

## Alternatives turned down

- **A preview read of the procedure's text alone** (fill the steps in without starting): two
  renderings of a run that could drift apart, and the refusals (a value changing the steps' shape,
  a title that can't be written) would need copying. Turned down for running the start itself.
- **Taking the vault's id generator:** advances it on every keystroke and makes tests that seed it
  depend on how often the preview asked. Turned down.
- **An MCP tool:** not in the proposal; an agent reads the procedure. Not added.
- **Cancelling stale requests:** the core's reads are synchronous on both shells; a sequence number
  is enough to drop a late answer.

## Conventions taken during the build

- `remind` is the first `@remind` (a step rarely has more; the chips name one).
- A branch that leads back to a section open above it (a loop, `No → [[#Enterprise setup]]`) is
  named but not opened again (assumed 2026-12-10, not confirmed).
- While a value is refused the region says the preview returns once the values can go in, rather
  than showing the last good preview (assumed 2026-12-10, not confirmed).
- The dialog's form scrolls between its title and buttons (`.dialog--procedure > form`).
