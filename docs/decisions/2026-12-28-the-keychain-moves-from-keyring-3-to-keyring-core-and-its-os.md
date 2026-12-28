---
title: The keychain moves from keyring 3 to keyring-core and its OS stores
date: 2026-12-28
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [docs/SPEC.md R-3.3.61, docs/SPEC.md R-3.4.31]
tests: [crates/vault-core/tests/os_keychain.rs, crates/vault-cli/tests/sync_e2e.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Marking 0.2.0 on 2026-12-28, `make check` failed in `cargo deny`: RUSTSEC-2026-0724 (published
2026-12-26) in `zbus` 4.4.0, which the CLI and the desktop app reached through `keyring` 3.6.3
(`secret-service` 4) to keep a sign-in in the Secret Service on Linux. A peer on the user's session
bus can cut a program off from it: keychain calls then fail until a restart. Patched: `zbus`
^5.19.1 or >= 6.9.0; `keyring` 3 requires `zbus` ^4. Offered a written exception for 0.2.0 or the
move first, the product owner chose: "lets fix the security advisory, then tag v0.2.0".

## Decision

- The OS keychain is one adapter, `vault_core::sync::account::OsKeychain` (feature `keychain`),
  used by the CLI and the desktop app (each had its own copy). It holds a store of its own, made on
  first use, never a process-wide default: `keyring-core` 1.1 with `apple-native-keyring-store`
  (the user's login keychain, macOS), `windows-native-keyring-store` (Windows) and
  `zbus-secret-service-keyring-store` 2.0 (Secret Service over `zbus` 6.9, other Unix, its own
  executor: `rt-default`, so a blocking call inside the app's tokio runtime starts no runtime).
  iOS and Android have no store yet and answer as a missing keychain (the credentials file).
- The entries stay where 0.1.x put them, so nobody is signed out by the update. Each store's
  defaults find keyring 3's: the Secret Service searches by `service` and `username` (keyring 3
  also set `target = default` and `application = rust-keyring`, which the search still matches,
  and a new token replaces the item in place), Windows by the target name `{user}.{service}`,
  macOS by the generic password's service and account in the user keychain. Linux is pinned by
  `tests/os_keychain.rs` against a real gnome-keyring on a private session bus (planting the item
  as keyring 3 wrote it); Windows and macOS by reading the stores' code (their CI runners have
  no keychain a test can use unattended).
- gnome-keyring joins the gate's system packages (`scripts/setup.sh`, check.yml).
- In the same run `field-offset` 0.3.6 (through GTK, Tauri) was yanked with every release before
  0.3.8; it is locked at 0.3.8.

## Alternatives turned down

- An `[advisories] ignore` for RUSTSEC-2026-0724 with a reason, the move in 0.2.1: offered, turned
  down by the owner.
- `keyring` 4.2 (the umbrella crate): its Linux store is `zbus-secret-service-keyring-store` 1
  (`zbus` 5.19.1, patched only since 2026-12-28) and it adds the Linux kernel keyutils store;
  the stores directly give `zbus` 6.9 and only what is used.
- The `dbus-secret-service` store (libdbus, no zbus): it needs libdbus built in, vendored C for the
  static musl CLI builds.
- `keyring_core::set_default_store`: process-wide state; the adapter keeps its store.
