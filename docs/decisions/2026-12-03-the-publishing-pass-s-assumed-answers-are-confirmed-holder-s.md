---
title: 'The publishing pass''s assumed answers are confirmed: holder, SPDX lines, trademarks, crate names, CLA, repository URL, old vault token deleted'
date: 2026-12-03
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [release, security]    # one or two of the spec's areas, e.g. invoicing
spec: ["3.3", "5"]           # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The publishing pass (docs/proposals/publishing-pass.md) was built on 2026-12-02 on the recommended
answers to its Q1–Q6, and the CLI's old vault token rule (app-sync §Q12 (a), revised after the
review loop: an old `.allmend/local/credentials` is deleted unread, never imported) was built on
the most conservative reading; all marked `(assumed 2026-12-02, not confirmed)`. Shown the open
list, the product owner answered: "your recommendation on all." (product owner, 2026-12-03),
recorded in the proposal's §Q-a as "Q1–Q6 and Q12 as assumed (confirmed)".

## Decision

Confirmed as built, and the assumption marks for exactly these answers removed:

- **Q1** copyright holder Wille Faler (NOTICE, `Cargo.toml` `authors`, `app/package.json`
  `author`, Tauri `copyright`): SPEC §5 Licence.
- **Q2** the SPDX line only per file, copyright in NOTICE: SPEC §5 Licence.
- **Q3** a short TRADEMARKS.md, no claim of registration: SPEC §5 Licence.
- **Q4** crate names kept, nothing published to crates.io: SPEC §5 Licence.
- **Q5** CONTRIBUTING says a CLA is required and will be linked: SPEC §5 Licence.
- **Q6** repository URL `https://github.com/chaordic-io/allmend` (it carried no mark in the spec;
  confirmed in the proposal).
- **Q12** (app-sync §Q12 (a), as revised): the CLI's device token never lives in a vault folder,
  and an old `.allmend/local/credentials` is deleted unread, never imported. R-3.3.61; decision
  2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old- (its revision).

Also updated: decision 2026-12-02-the-agpl-is-applied-through-spdx-lines-a-notice-and-a-gate-c,
and the proposal's header note, Assumptions, §3.3, §Q1 and Built sections. The owner's answers to
Q7–Q11 are in the proposal's §Q-a; Q9 and Q11 are built in step 12e, Q8 by the main session.

## Alternatives turned down

- Q1 (b) a company as holder; Q2 (b) a full header per file; Q3 (b) no trademark notice, (c) a
  fuller policy after a lawyer's review; Q4 (b) renaming the crates now; Q5 (b) naming a CLA
  service; Q6 (b) another public home.
- Q12: importing the old vault token (only for the vault's own server, only when none is stored,
  or after asking), or reading it without importing: each lets an agent in the vault plant a token
  for an account it controls (decision 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-).
