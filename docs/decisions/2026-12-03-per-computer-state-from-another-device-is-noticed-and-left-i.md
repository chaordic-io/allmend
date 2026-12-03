---
title: 'Per-computer state from another device is noticed and left in place, never moved aside'
date: 2026-12-03
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, format]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.3.1"]                     # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/vault/device/tests.rs, crates/vault-core/src/session/tests/sync_conflicts.rs]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The proposal (§3.2) said: when `device.json` names another device, rebuild what is derived and
"move the old folder aside as `.allmend/local.from-<device>-<date>`, which is hidden and kept".
The spike (docs/spikes/2026-12-03-bring-your-own-sync.md §1.2, §5) ran Syncthing with two
instances and found that the move "propagates as a rename. The other machine's **live** folder is
renamed under it: its `write.lock` file moves away while it may be flock-held, its history log
moves, and the new `device.json` arrives in its place. The other machine then sees a foreign stamp
and moves its own folder aside. The two machines ping-pong."

## Decision

On a stamp of another device (R-3.3.116), nothing in `.allmend/local/` is moved or deleted:

- the stamp is rewritten with this device;
- a case-rename record (R-3.3.5) is renamed to `case-rename.from-<device>.json` and kept, never
  acted on, since only the computer that wrote it knows its temporary names;
- the other device's lock records are broken at once (R-3.3.115);
- derived state (search index, PDF text) is checked against the files by content hash, as every
  open does already;
- the app tells the person once per device (R-3.6.141), with the fix for their tool.

The real fix is keeping the folder out of the sync (`.allmend/.gitignore`, Dropbox's attribute,
Syncthing's `.stignore`). Where a tool can't (iCloud Drive, OneDrive), the stamp flips between the
computers and their history logs can land in the tool's conflict copies of the log, which history
does not read: kept, not merged (§Q1 (a); confirmed by the product owner 2026-12-03, decision
2026-12-03-bring-your-own-sync-s-assumed-answers-q1-to-q3-are-confirmed).

## Alternatives turned down

- **Move the folder aside** (the proposal's design): contradicted by the spike, as above.
- **Copy it aside, then reset it:** each open after the other computer's would copy the whole
  history again, and the copies sync too: unbounded growth.
- **Per-device folders (`.allmend/local/<device>/`)** (spike §5 (ii)): would fix the lock, the
  log and the ping-pong at once, but changes the layout every R-number of `.allmend/local/` names,
  and the lock must stay where a sandbox without a device finds it. Left for the owner with §Q1 (b)
  (state out of the vault).

## Tried and abandoned

- The move-aside design was built first (`Fs::set_aside_local`, `.allmend/local.from-…` hidden
  from listings and in `.gitignore`) and its tests passed, then removed when the spike's result
  arrived.

## Amendments

- 2026-12-03, review question 24 (answered by the product owner's standing instruction: take the
  recommended answer, marked assumed): the vault's stamp `.allmend/local/device.json` also
  records this computer's machine, a keyed SHA-256 hash of the operating system's machine id
  (`/etc/machine-id` or `/var/lib/dbus/machine-id` on Linux, `IOPlatformUUID` from `ioreg` on
  macOS, `MachineGuid` from `reg query` on Windows; all readable without privileges; only the
  hash is stored, as machine-id(5) asks, since the folder may be synced). A stamp of another
  device with this machine is another user account of this computer: no notice, the case-rename
  record is not set aside, the stamp is left as it is. Without a machine id the behaviour is as
  above. The ids are read by running `ioreg` and `reg.exe` (absolute paths, no console window),
  once per process, rather than adding a crate (`machine-uid`, `winreg`, or `windows-sys`'s
  registry feature): E6, the programs ship with the systems. Turned down: declaring a vault
  shared by two accounts of one computer unsupported. Known gap: cloned VMs that share a machine
  id count as one computer. The stamp also records the names of the computers that stamped it,
  for OneDrive's copies (decision 2026-12-03-sync-tools-and-their-conflict-copy-names-are-data-and-a-copy).
  R-3.3.116, `crates/vault-core/src/vault/device/computer.rs`, tests in
  `crates/vault-core/src/vault/device/tests.rs`. Confirmed by the product owner on 2026-12-03
  (decision 2026-12-03-the-answers-to-review-questions-24-to-30-on-bring-your-own-s).
