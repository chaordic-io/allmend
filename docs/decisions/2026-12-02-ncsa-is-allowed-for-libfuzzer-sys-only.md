---
title: NCSA is allowed for libfuzzer-sys only
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [search]               # one or two of the spec's areas, e.g. invoicing
spec: ["R-3.2.48"]
tests: []                    # enforced by `make deny` (cargo-deny), not by a test
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question dependencies#1 (2026-12-02): the PDF helper's fuzz targets
(`crates/vault-core/fuzz`, their own workspace and `Cargo.lock`, run by `make fuzz`) depend on
libfuzzer-sys, licensed "(MIT OR Apache-2.0) AND NCSA" (libFuzzer is LLVM's, under the University
of Illinois/NCSA licence). deny.toml's allow list has no NCSA, so `make deny` checked that
workspace for advisories, bans and sources but not licences: a licence change in its tree would
have gone unnoticed. Whether to allow NCSA is a licence call, which is the product owner's; this is
the recommended answer, built as an assumption (assumed 2026-12-02, confirmed by the owner 2026-12-08).

## Decision

- deny.toml allows NCSA through a crate-scoped exception for `libfuzzer-sys@0.4.13` only, not on
  the global allow list: no shipped crate may bring NCSA in unnoticed, and a new libfuzzer-sys
  version is looked at again (the fuzz run fails until the exception follows it).
- `make deny` (and so CI's `make check`) checks the fuzz workspace's licences too:
  `check licenses advisories bans sources`.
- The product's own run passes `-A license-exception-not-encountered`: its workspace never links
  libfuzzer-sys, so the exception is unmatched there by design. The fuzz run, which does link it,
  still catches a stale exception.
- The fuzz toolchain was already pinned in the Makefile: `FUZZ_NIGHTLY := nightly-2026-11-01` and
  cargo-fuzz `0.13.2` installed `--locked` under `target/tools`; nothing changed there.
- The licence point awaits the product owner. NCSA is a permissive, BSD-style licence, and the
  fuzz targets are a development tool that is never built into the app, the CLI or the server.

## Alternatives turned down

- NCSA on the global allow list: it would admit NCSA in shipped code without a look.
- Leaving the fuzz workspace's licences unchecked: a licence change in its tree would go unseen.
- A second deny.toml for the fuzz workspace: two allow lists to keep in step, where one is the
  policy (deny.toml's header).
- Allowing unmatched exceptions globally (`unused-license-exception`): it would also hide a
  stale exception in the run that should catch it.
