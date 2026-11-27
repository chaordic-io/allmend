---
title: 'The CLI credentials file is owner-only on Windows through icacls, with a Windows CI job'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [cli]                  # one or two of the spec's areas, e.g. invoicing
spec: ["3.3"]                # the docs/SPEC.md section(s)
tests: ["crates/vault-cli/src/remote.rs: r_3_3_61_the_credentials_file_is_owner_only (Unix and Windows branches)", ".github/workflows/check.yml: cli-windows"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 23 (vault-cli): "The credentials file is restricted to its owner only on Unix."
On Windows the file kept the folder's inherited access list. The product owner answered "Take the
recommendation" on 2026-11-27: "Restrict it with icacls on Windows and add a Windows CI job for the
CLI."

## Decision

On Windows the CLI runs `icacls <file> /inheritance:r /grant:r <USERDOMAIN>\<USERNAME>:F` after
creating the credentials file and before writing the token into it; if that fails, nothing is
written and the command fails with the reason. On Unix the file stays mode 0600. A `cli-windows`
CI job (windows-2025, like the desktop job's pinned image) builds every `vault-cli` target and runs
its unit, `cli` and `mcp_stdio` tests; `sync_e2e` needs Linux containers, which Windows runners do
not have, and runs in the gate. R-3.3.61.

## Alternatives turned down

- Keep the inherited access list on Windows (current): other accounts on the machine, and
  administrators' groups, may read the device token.
- Add a Windows ACL crate: a new dependency for one call that `icacls`, part of Windows, makes.
- State the limitation and warn: leaves the token readable.

## Conventions taken during the build

- The file is now opened without truncating, restricted, then emptied and written, so a failed
  restriction never leaves a token in a file others can read, nor loses the tokens already in it.
- The CI job uses `windows-2025` (pinned like the other jobs) rather than `windows-latest`.
