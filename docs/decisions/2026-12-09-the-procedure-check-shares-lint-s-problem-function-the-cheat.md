---
title: 'The procedure check shares lint''s problem function; the cheat sheet builds its examples from per-market words'
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.52, R-3.6.165, R-3.6.101]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/tests/procedure_check.rs, app/src-tauri/tests/core_bridge.rs, crates/vault-wasm/js/test/wasm.test.ts, crates/vault-wasm/js/test/wasm.timing.test.ts, app/src/shell/editor/ProcedureHelp.test.tsx, app/src/core/tauri.test.ts, app/src/core/wasm.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Steps 3 and 4 of docs/proposals/procedure-guidance.md (§3.3), built from the product decision
2026-12-09-procedures-explain-themselves-an-empty-state-brief-a-worked- (idea 3: a cheat sheet and
the procedure's problems in the side panel). The proposal fixed the call's shape as a convention
(`procedureCheck(path, text)` → null or `{ inputs, steps, sections, decisions, problems }`); how
the core makes the problems, and how the app shows examples of a format it may not write, were
left to the build.

## Decision

- **One function makes the problems.** `lint::procedure_problems(note, procedure)` gives the
  per-note diagnostics (`procedure-invalid-inputs`, `procedure-missing-section`,
  `procedure-unknown-input`) each with the section or input it names; lint's `lint_procedure`
  keeps only the diagnostics, `session::procedure_check` only code, severity, line and name. So
  the side panel and `allmend lint` never disagree (a property test compares them over generated
  procedures).
- **A plain note costs no second parse.** `format::procedure::is_procedure_source(text)` reads only
  the frontmatter (the parser's own frontmatter reader); a property test pins it to
  `is_procedure` of the full parse. The WASM timing test measures a 2,000-line note's parse and
  check in one frame, and a 2,000-line procedure's check in a frame of its own.
- **The examples are built from words.** The catalogues hold each market's words (the step, the
  decision, its option, the section, the input); the sheet puts them in the format's syntax
  (`- [ ] `, `→ [[#…]]`, `## `, `inputs: [...]`, `{{…}}`, `@due(+3d)`) as display text only. Nothing
  is parsed or written by the app. A test pins each locale's words to its worked example
  (R-3.1.90) and checks the examples, put together, with the real core: no problem.
- **One check at a time in the app.** `useProcedureCheck` keeps the latest text while a check
  runs and asks once more after it; an answer equal to the one shown sets no state, so a plain
  note re-renders nothing per keystroke.
- **The open state** is a per-device choice (`procedureHelpOpen` in browser storage, "false" when
  hidden), through `remembered` (moved from projectFilter.ts to platform/deviceSettings.ts so both
  share it).

## Alternatives turned down

- **Problems from `Session::lint`**: vault-wide and of the saved files (proposal §4).
- **A second implementation of the checks for the check call**: two places to keep in step;
  lint's own function is shared instead.
- **Whole examples as catalogue strings** (`"- [ ] Yes → [[#Contract]]"`): ICU treats `{` as an
  argument, so `{{client}}` would need quoting in twelve catalogues, and translators could break
  the syntax; words only keep the syntax in one place and every catalogue plain.
- **The full parse to tell a plain note**: a second parse of every note per keystroke for a
  question the frontmatter answers.

## Conventions taken during the build

- `steps` counts the top-level tasks of the main path and of every section (an option is no step);
  `sections` are names; `decisions` a count; `name` is the input as written, trimmed.
- "Start procedure…" is shown only while the core lists the note as a procedure (an unsaved
  `type: procedure` line shows the sheet without it); confirmed by the owner 2026-12-10
  (2026-12-10-start-procedure-in-the-writing-guide-shows-only-once-the-not.md).
- The closing line "Type / for Decision, Section and Input." is left out until the "/" items exist
  (proposal step 6): claims match the code.
- The "?" glyph is `GLYPHS.help`, the button named by `procedure.helpShow`.
