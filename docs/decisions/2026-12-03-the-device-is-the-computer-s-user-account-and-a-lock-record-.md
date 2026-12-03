---
title: 'The device is the computer''s user account, and a lock record of another device is stale at once'
date: 2026-12-03
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, format]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.3.1"]                     # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/vault/device/tests.rs, crates/vault-core/src/vault/fs/lease/tests.rs]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/bring-your-own-sync.md §3.2 (accepted by the product owner, 2026-12-03: "Can weadd
"make your own sync" safe to the backlog? … I think this also goes to 0.1.0"): a device stamp in
`.allmend/local/device.json`, and "a lock folder whose owner record names another device is
treated as stale at once". The build brief added: "do not weaken the cross-VM lock semantics for
the SAME device". The proposal left open what a device is. An app on the host and an agent in a
container or VM share one vault folder and one lock (R-3.3.7, decision
2026-11-30-writers-also-take-a-lock-directory-with-a-lease-so-the-write), so a per-process or
per-kernel id would make the two "different devices" and break the lock between them.

## Decision

- A device is the computer's user account: a random id (32 lowercase hex digits) in `device.json`
  in the account's **local** data folder (`%LOCALAPPDATA%\allmend`, `~/Library/Application
  Support/allmend`, `$XDG_DATA_HOME/allmend` or `~/.local/share/allmend`). The desktop app makes it
  at its start; the CLI only reads it (R-3.3.115).
- A sandbox (a container or VM that does not share the account's data folder) therefore has no
  device: it never stamps, never judges another device and keeps the 10-second lease, exactly as
  before. A sandbox that does share the data folder has the same device, which is right.
- A writer with a device writes it into its lock-folder record. A waiter with a device breaks, at
  once and by name, each record that names another device and was not written on its own kernel
  (boot id); the rest of the folder is judged by R-3.3.7 as before.
- `NativeFs::with_device` carries it; nothing reads the environment implicitly (tests stay
  deterministic).

## Alternatives turned down

- **The id in the config folder** (`~/.config/allmend`): people sync dotfiles between computers,
  which would give two computers one device. Turned down for the local data folder.
- **The CLI makes the id too:** a CLI in a fresh sandbox would make its own and then treat the
  host's stamp and lock records as another computer's: it would break a lock the host really holds.
- **A per-kernel id (the boot id):** a VM on the same computer would be "another device".
- **A shorter lease for another device's record instead of "at once":** the spike showed a lock
  folder only arrives through Syncthing once it is frozen (spike §5), so waiting adds nothing.

## Amendments

- 2026-12-03, review question 29 (answered by the product owner's standing instruction: take the
  recommended answer, marked assumed): where neither the record nor the waiter names a kernel
  (macOS and Windows write none; only Linux has a boot id), the two may be user accounts of one
  computer, so the record is **not** broken at once but waits out the R-3.3.7 lease, the
  conservative choice. The immediate break above therefore holds on Linux only. R-3.3.115 and
  R-3.3.7 say so, marked as assumed until the product owner confirmed it on 2026-12-03 (decision
  2026-12-03-the-answers-to-review-questions-24-to-30-on-bring-your-own-s). Turned down for now: a per-boot
  id on macOS (`kern.boottime`) and Windows (boot time from `GetTickCount64`), which would bring
  the immediate break back there, and restoring the break with the risk to another account's
  live lock.
