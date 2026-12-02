---
title: pin-project-lite moves to 0.2.19, every earlier release being yanked
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [build]                # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

`make deny` failed on 2026-12-02 (`yanked = "deny"` in deny.toml): the lockfiles' pin-project-lite
0.2.18 (a transitive dependency of tokio, tracing and others) was yanked. Every release from 0.2.10
to 0.2.18 is yanked; 0.2.19, published the same day, is the only one that is not.

## Decision

Both lockfiles (the workspace's and crates/vault-core/fuzz's) take pin-project-lite 0.2.19
(`cargo update -p pin-project-lite --precise 0.2.19`). Its changelog in the author's repository
(taiki-e/pin-project-lite, CHANGELOG.md) says why: 0.2.19 fixes parsing bugs where the macro accepted
syntax that violates the drop guarantee or bypasses its checks, and 0.2.11 to 0.2.18 were yanked for
them. Same author, same licence (Apache-2.0 OR MIT).

## Alternatives turned down

- Waiting for a release some days old, as decision 2026-11-28-find-in-note-uses-codemirror-search-with-a-bar-of-our-own
  did: there is no older release that isn't yanked, so the gate would stay red, and the yanked ones
  carry the soundness bug.
- An exception for the yanked crate in deny.toml: keeps a known soundness bug and weakens the check.
