---
title: The CLI keeps device tokens in the OS keychain through the keyring crate
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [sync]
spec: ["3.3"]
tests: [crates/vault-cli/tests/sync_e2e.rs]
superseded-by:
---

## Trigger

The coordinator's brief for the CLI's sync commands: "`vault login <server>` (stores the device token
in the OS keychain via the `keyring` crate — add to workspace deps; fallback:
`.vault/local/credentials` with 0600 and a warning)".

## Decision

- `keyring` 3.6 with the macOS and Windows native stores and, on Linux, the Secret Service through
  its pure-Rust backend (`async-secret-service`, `tokio`, `crypto-rust`: zbus, no libdbus to build
  against). Service `vault-cli`, account the server URL, the secret a small JSON object (token,
  device id, device name).
- Without a keychain (headless Linux, containers, CI) or with `VAULT_KEYRING=off`, a credentials
  file only its owner can read (0600), with a warning: the vault's `.vault/local/credentials`, or,
  with no vault in scope (`login` before `clone`), `$XDG_CONFIG_HOME/vault/credentials`.
- `reqwest` (blocking, rustls) joins the workspace dependencies for the CLI's calls to `vaultd`
  (login, agent tokens); `vault-core` already uses the same version for its HTTP transport.
- Rules: docs/SPEC.md R-3.3.61 to R-3.3.66.

## Alternatives turned down

- **`keyring`'s Linux kernel keyring (`linux-native`):** no D-Bus needed, but the keys go at logout
  or reboot, so the product owner (on Linux) would log in again after every restart.
- **`keyring`'s `sync-secret-service`:** links libdbus, a C build dependency on every Linux builder.
- **Only a credentials file:** simpler, but a long-lived bearer token in a file is weaker than the
  keychain wherever one exists (E7).
- **`keyring` 4:** a new major version whose store API changed; 3.6 is the widely used line.
