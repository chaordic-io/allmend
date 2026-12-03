---
title: 'Dropbox''s ignore attribute is set by itself only on a new .allmend/local'
date: 2026-12-03
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: ["3.3.1", "3.6"]                     # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync_tools/tests.rs, crates/vault-core/src/session/tests/sync_conflicts.rs]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

§Q2 of docs/proposals/bring-your-own-sync.md, not answered yet; the build brief: "Q2 (a): set
Dropbox's ignore attribute on `.allmend/local` ourselves (and say so)". The spike (§3, from
Dropbox's help page "How to set a Dropbox file or folder to be ignored", read 2026-12-03): an
ignored item that was already synced "will be deleted from the Dropbox server and your other
devices"; under macOS's File Provider the attribute is `com.apple.fileprovider.ignore#P`.

## Decision

- An open sets the attribute itself only when the vault is in a Dropbox folder and it is about to
  make `.allmend/local` (nothing in it was synced), and the notice says so (R-3.3.118, R-3.6.141).
- An existing `.allmend/local` gets it only when the person presses the notice's button, after the
  notice says Dropbox then removes the folder from its server and the other computers.
- Syncthing's `.stignore` is never edited; the line is shown with Copy (§Q2 (a) as recommended).
- The attribute name per platform is `com.dropbox.ignored` (macOS), `user.com.dropbox.ignored`
  (Linux), the stream `com.dropbox.ignored` (Windows), `com.apple.fileprovider.ignore#P` under
  `Library/CloudStorage`, set with rustix (already a dependency) or std's stream path; no new crate.

## Alternatives turned down

- **Set it on every open, as §Q2 (a) read literally:** on a vault already synced, the other
  computer's live `.allmend/local` would be deleted under it.
- **The `xattr` crate:** rustix already offers `setxattr`/`getxattr` on Linux and macOS.
