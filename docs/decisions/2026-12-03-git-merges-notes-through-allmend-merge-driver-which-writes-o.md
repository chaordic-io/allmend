---
title: 'git merges notes through allmend merge-driver, which writes our conflict callout and exits 0'
date: 2026-12-03
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: ["3.3.3"]                     # the docs/SPEC.md section(s)
tests: [crates/vault-cli/tests/git_merge.rs, crates/vault-core/src/sync_tools/tests.rs, app/src/shell/SyncConflicts.test.tsx]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/bring-your-own-sync.md §3.4 and §Q3, not answered yet; the build brief: "Q3 (a):
`allmend merge-driver` writes our conflict callout (never git markers), exits 0". The spike (§2)
ran git 2.39.5 with a custom driver: `%O %A %B %P` are temp files and the path, the driver writes
into `%A`, exit 0 is clean; it also runs on rebase and cherry-pick with the sides swapped; a clone
without the program on `PATH` "falls back to a conflict with our side only and no markers".

## Decision

- `allmend merge-driver <base> <ours> <theirs> <path>` merges with vault-core's merge3 and writes
  the result into `<ours>`, exit 0, clashes as a conflict callout labelled `git: the other side`
  (never "this computer", because of rebases). Not UTF-8: `<ours>` untouched, exit 1 (R-3.3.119).
- `allmend init --git [--dry-run]` and Settings → Vault write `*.md merge=allmend` to the vault's
  `.gitattributes` (through the vault, appended) and a `[merge "allmend"]` section with the CLI's
  **absolute** path to the repository's config, through `config.lock` as git does (R-3.3.120).
- Marked as assumed in the spec until the owner answered §Q3: confirmed on 2026-12-03 (decision
  2026-12-03-bring-your-own-sync-s-assumed-answers-q1-to-q3-are-confirmed).

## Alternatives turned down

- **§Q3 (b), leave git's markers on a clash:** `git pull` stops on every clashing note; the app
  reads markers anyway (R-3.1.87) for clones without the driver.
- **`allmend` on `PATH` in the driver line:** a clone where it is not on `PATH` keeps only one
  side in the file (spike §2).
- **Running `git config` to write the section:** the app would need git on `PATH`; appending the
  section is what git's own format allows.

## Amendments

- 2026-12-03, review questions 26 and 28 (answered by the product owner's standing instruction:
  take the recommended answer, marked assumed): a `[merge "allmend"]` section whose `driver` is
  not this program's command (an allmend that moved or was reinstalled elsewhere) counts as
  needed: `GitSetup.config_driver` and the CLI output name the command it has now, and applying
  rewrites only its `driver` line(s) (or adds one after the section's header), through
  `config.lock` as before, reported as written. So `allmend init --git` and Settings → Vault
  repair a moved install. Turned down: leaving a stale section alone, and only warning.
- 2026-12-03, review question 27 (the same instruction): `allmend init <folder> --git --dry-run`
  on a folder that is no vault yet writes nothing at all, neither the vault nor the folder; it
  reports the vault it would make and what `--git` would add. Turned down: making the vault and
  dry-running only git's part (the help said it writes nothing), and refusing the combination.
  R-3.3.120; tests in `crates/vault-cli/tests/git_merge.rs` and
  `crates/vault-core/src/sync_tools/tests.rs`.
- Questions 26–28 confirmed by the product owner on 2026-12-03 (decision
  2026-12-03-the-answers-to-review-questions-24-to-30-on-bring-your-own-s).
