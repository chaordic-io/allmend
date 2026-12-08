---
title: 'New vaults get eight starter templates, written per market'
date: 2026-12-03
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.75, R-3.1.88, R-3.3.3, R-3.3.98, R-3.3.121, R-3.6.146, R-3.10.50]
tests: [crates/vault-core/src/vault/starter/tests.rs, crates/vault-core/src/session/tests/starter.rs, crates/vault-cli/tests/cli.rs, app/src-tauri/tests/core_bridge.rs, app/src/shell/notes/templates.test.tsx, app/src/i18n/newVaultStarters.test.ts, app/src/test/e2e/starterTemplates.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-03: "Also, at the moment, we have no note templates. Do you hav thoughts
on a few good ones we could add by default?", then "1:1 notes seem a good addition." and "I think we
add research and 1:1 to the list as well." (docs/proposals/starter-templates.md, accepted).

## Decision

- `allmend init` and the apps write eight starter templates into a new vault's templates folder:
  Meeting notes, Daily note, Project brief, Agent task brief, Decision record, Weekly review, 1:1
  notes, Research note. This replaces the assumption that init makes none (R-3.1.75, notes-round
  §Q1 (a)).
- They are written for each of the twelve launch locales, file names included; the app passes its
  language, the CLI `--locale` or the system's. Tokens and markers stay the format's.
- They are ordinary notes. Nothing writes one again except init and the explicit "Add starter
  templates" (Settings → Vaults, the templates folder's menu, `allmend templates add-starter`),
  which writes only those the vault lacks and never overwrites.
- The daily-note button uses the Daily note template (by file name, any locale) when no
  `daily_template` is set.
- Timing: before 0.1.0 *(assumed 2026-12-03, confirmed by the owner 2026-12-08; proposal §Q1 (a))*.

## Alternatives turned down

- Templates written on every open when missing: a deleted template would come back; the owner's
  vault would change without being asked.
- English file names in every locale (the texts localised): the notes tree shows file names, and a
  German vault would list "Meeting notes" beside "Besprechungsnotizen"'s heading.
- Texts in the app's catalogues and written by the UI: the core is the one implementation of the
  format, and the CLI needs them too.
- `daily_template` written into the config by init: an existing vault given the starters later
  would need a config edit too, and a renamed template would leave the key pointing nowhere.

## Tried and abandoned

- The proposal's draft bodies as written: `# {{title}}` headings (the picker would list eight
  "{{title}}"s), `@assign(agent:)` (an assignee named `agent:`), `Context: [[]]` (no list, an empty
  link), a placeholder `Outcome:` line (read as the task's answer), empty-title tasks and tasks in
  the Daily note (blank rows piling up in Today). See the proposal's Built list.

## Conventions taken during the build

In docs/proposals/starter-templates.md §Built.
