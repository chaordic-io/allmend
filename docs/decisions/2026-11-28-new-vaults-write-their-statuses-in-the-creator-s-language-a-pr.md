---
title: 'New vaults write their statuses in the creator''s language; a project closed through an outer one follows it'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.6"]
tests: [crates/vault-core/src/vault/tests.rs r_3_1_65_init_writes_the_given_statuses_and_they_round_trip, crates/vault-cli/tests/cli.rs r_3_1_65_init_writes_the_english_statuses, app/src-tauri/tests/core_bridge.rs r_3_1_65_a_new_vault_gets_the_ui_s_statuses, app/src/i18n/newVaultStatuses.test.ts, app/src/shell/Shell.test.tsx, app/src/shell/notes/ProjectStatus.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review questions app-ui-core#2 (a vault without `statuses` showed English status names beside
translated To do, Done and Cancelled) and app-ui#2 (a project closed only through an outer one was
labelled Archived but offered "Archive project"). Answer: "a and a seems easiest, right?
Translating contents of markdown on the fly seems overkill." (product owner, 2026-11-28)

## Decision

- A new vault gets `statuses` written into its `config.toml` in the creating client's language
  (the app's catalogue defaults, per-locale data; the CLI's English, assumed); from then on the
  names are file data, never translated on screen. Existing vaults keep the English defaults.
- A project's menus follow its shown status: a project closed only through an outer project offers
  no own-status actions and names the outer project that closes it.

## Alternatives turned down

- Translating the default names on screen while files keep English: the app and the files would
  disagree, and agents would see other names than people.
- English defaults for every locale: one menu in two languages.
- A project's menu following its own status while its label shows the inherited one.
- Labelling it "Archived with <outer>" while keeping the own-status actions.

## Confirmed later

- A folder named on the desktop app's command line that becomes a vault before the app has loaded
  its language gets the English default names (the Rust side can't see the catalogues then). Asked
  with a recommendation; answer "accept" (product owner, 2026-11-28).
