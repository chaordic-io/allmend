---
title: A failed vault clone is left set up and says how to finish
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [cli]                  # one or two of the spec's areas, e.g. invoicing
spec: ["3.3"]                # the docs/SPEC.md section(s)
tests: ["crates/vault-cli/src/remote.rs: r_3_3_63_a_failed_first_sync_says_how_to_finish", "crates/vault-cli/tests/sync_e2e.rs: r_3_3_61_login_clone_sync_watch_and_tokens_against_vaultd"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 21 (vault-cli): "What should a failed `vault clone` leave behind?" Clone writes the
config, the remote and the copied credentials before the first sync; when that sync failed the
folder was half-cloned, `vault clone` again failed with "not empty", and nothing said that
`vault sync` would finish it. The product owner answered "Take the recommendation" on 2026-11-27:
"Leave the partial vault and say 'run vault sync in <path> to finish'."

## Decision

Once the vault is set up (config, remote, credentials written), a failure of opening it or of the
first sync leaves the folder as it is and the error, with its exit code unchanged, ends with the
line "the vault is set up; run `vault sync` in <path> to finish". R-3.3.63.

## Alternatives turned down

- Leave the folder and report only the sync error (current): the user cannot tell how to recover.
- Remove what clone created (when the folder was missing or empty before) so `vault clone` can be
  retried: deleting files is riskier than leaving a vault a sync can finish.
