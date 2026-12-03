---
title: 'The answers to review questions 24 to 30 on bring-your-own-sync are confirmed'
date: 2026-12-03
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync, format]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.3"]         # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The review loop on bring your own sync (step 12c) raised seven questions (24–30 on the owner's
open list; `.claude/review/history.jsonl`). The main session answered each on the product owner's
standing instruction (take the recommended answer, marked assumed) and recorded the answers in the
spec on 2026-12-03, marked `(assumed 2026-12-03, not confirmed)`. Shown the open list, the
product owner answered: "your recommendation on all." (product owner, 2026-12-03).

## Decision

Confirmed as recorded, and the spec's assumption marks for exactly these answers removed:

- **24** (vault-core-vault-history#5) Two user accounts on one computer: the device stamp records
  a keyed hash of the machine id, and a stamp of another device with this machine is this
  computer's (no notice, case-rename record kept in place, stamp left). R-3.3.116; decision
  2026-12-03-per-computer-state-from-another-device-is-noticed-and-left-i (amendment).
- **25** (vault-core-sync#1) A OneDrive `<stem>-<host>` name is a copy only when `<host>` is a
  known computer's name; any other is a `possible-sync-conflict-copy` that stays a note. R-3.1.86;
  decision 2026-12-03-sync-tools-and-their-conflict-copy-names-are-data-and-a-copy (amendment).
- **26, 28** (vault-core-sync#4, vault-cli#5) A `[merge "allmend"]` section whose `driver` names
  another program is reported and has its `driver` line rewritten through `config.lock`.
  R-3.3.120; decision 2026-12-03-git-merges-notes-through-allmend-merge-driver-which-writes-o.
- **27** (vault-cli#6) `allmend init <new folder> --git --dry-run` writes nothing at all. R-3.3.120;
  the same decision.
- **29** (delta2#1) On macOS and Windows (no kernel id on either side) another device's lock
  record waits out the R-3.3.7 lease instead of an immediate break. R-3.3.7, R-3.3.115; decision
  2026-12-03-the-device-is-the-computer-s-user-account-and-a-lock-record- (amendment).
- **30** (vault-core-format, the diff3 base) An id in a diff3 base never counts toward
  `duplicate-id`. R-3.1.87 (split out of its mark); decision
  2026-12-03-sync-tools-and-their-conflict-copy-names-are-data-and-a-copy (amendment).

Not among them and still marked: the earlier vault-core-format question on `lint` and `lint --fix`
with git's markers (R-3.1.56, R-3.1.87) and the app-ui-core question on the quoted "Only in"
label (R-3.6.142).

## Alternatives turned down

The options each question listed and the recorded answers turned down (in the amendments of the
decisions above): a per-boot id on macOS and Windows to keep the immediate break; any hyphenated
suffix as a OneDrive copy, or the NetBIOS upper-case shape; leaving a stale driver section alone
or only warning; creating the vault on a dry run, or refusing the combination; counting base
lines like a side; declaring a vault shared by two accounts of one computer unsupported.
