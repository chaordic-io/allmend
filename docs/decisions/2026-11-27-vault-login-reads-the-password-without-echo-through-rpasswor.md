---
title: vault login reads the password without echo through rpassword
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [cli]                  # one or two of the spec's areas, e.g. invoicing
spec: ["3.3"]                # the docs/SPEC.md section(s)
tests: ["crates/vault-cli/tests/sync_e2e.rs: r_3_3_61_login_clone_sync_watch_and_tokens_against_vaultd (the piped and VAULT_PASSWORD paths)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 22 (vault-cli): "The interactive `vault login` password echoes on the terminal."
`login` read the first line of stdin, which a terminal echoes. The product owner answered "Take
the recommendation" on 2026-11-27: "Add the rpassword crate (after the supply-chain check)."

## Decision

When `VAULT_PASSWORD` is not set and stdin is a terminal, `vault login` prompts `Password:` and
reads it with echo off through `rpassword::prompt_password` (the terminal device on Unix, the
console on Windows). When stdin is not a terminal (a pipe, a script) it still reads the first
line of stdin. `rpassword = "7.5.5"` is a workspace dependency used by `vault-cli` only. R-3.3.61.

Supply-chain check (2026-11-27): rpassword 7.5.5 (released 2026-11-10; regular releases through
2026; about 68 million downloads), Apache-2.0. It adds two crates to the lockfile, `rpassword` and
`rtoolbox` 0.0.6 (same author, Apache-2.0); its other dependencies, `libc` (Unix) and
`windows-sys` 0.61 (Windows), were already in the lockfile at the same versions. No build script,
no proc macros. `cargo deny check`: advisories, bans, licences and sources ok, no new duplicate.

## Alternatives turned down

- Keep reading stdin with echo: the password shows on screen and in terminal scrollback.
- `stty -echo` on Unix only, without a dependency: Windows would keep echoing, and the terminal
  stays without echo if the process is killed mid-prompt unless we restore it ourselves.

## Conventions taken during the build

- The prompt text is English ("Password: "), like the CLI's other text (R-3.3.53).
- The prompt is used only when stdin is a terminal, so piped input and tests keep working.
