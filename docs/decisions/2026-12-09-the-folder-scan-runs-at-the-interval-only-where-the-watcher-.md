---
title: The folder scan runs at the interval only where the watcher is not known to report every change
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.87]
tests:
  - app/src-tauri/src/changes/tests.rs (r_3_6_87_where_events_are_known_to_arrive_the_files_are_scanned_only_as_a_safety_net, r_3_6_87_the_files_are_scanned_at_every_check_unless_events_are_known_to_arrive)
  - crates/vault-core/src/vault/scan.rs (r_3_6_87_events_are_known_only_on_this_computer_s_disks)
superseded-by:               # set later: the file of the decision that replaced it
---

Amends docs/decisions/2026-11-30-the-app-also-checks-for-changes-on-a-timer.md. **Assumed
2026-12-09, not confirmed:** the owner's open question was whether "the 2-second folder check runs
only where the system's file watcher doesn't work"; this is the recommended answer, taken so the
work could go on, and marked so in the spec. Confirmed by the owner 2026-12-10 (2026-12-10-the-owner-confirms-the-assumptions-of-2026-12-09-and-2026-12.md).

## Trigger

The product owner, 2026-12-09: "it slows down/gets a bit laggy with really large, multi-vault
opened setup with hundreds and hundreds of files. Anything obvious that can be done?" and "We
should make sure that it works on large single vaults, and large multivaults". Measured with the
`scale:` cases of `make perf` (release desktop build, five vaults of about 1,500 notes): the
shell's CPU at rest went from 1.2 % of a core with one vault to 4.2 % with five, almost all of it
the scan of every vault's files every 2 seconds, which runs even where the watcher already
reports every change.

## Decision

- **The log's tail keeps the setting's interval everywhere** (it reads only what was appended, and
  is what brings another Allmend process's writes in from a sandbox).
- **The scan of the files runs at the interval only where the watcher is not known to report every
  change.** Where it is, it runs once a minute (`changes::SAFETY_NET`), as a safety net. Known: the
  vault folder is on a disk file system of this computer, read once when the vault opens
  (`vault_core::vault::scan::events_reported`): on Linux by `statfs` type (ext2/3/4, btrfs, XFS,
  tmpfs, overlayfs, ZFS, F2FS, bcachefs, FAT, exFAT, the kernel's NTFS), on macOS by type name
  (APFS, HFS+). Every writer of such a folder, a container's or VM's file sharing included, writes
  through this computer's kernel, which reports it.
- **Not known, so the scan keeps the interval:** FUSE and 9P (Docker Desktop's VirtioFS and gRPC
  FUSE, sshfs, WSL 2's Windows drives), network file systems (NFS, SMB: another computer's writes
  raise no event here), anything unrecognised, and Windows (no drive-type call without a new
  dependency; follow-up).
- The first check after a vault opens, or after the setting is turned on again, still only takes
  stock; turning it off and on keeps the vault's pace.

## Measured after

`make perf` `scale:` (release desktop, idle 30 s on Today, the vaults on ext4/overlayfs): the shell's
CPU with five large vaults 4.1–4.2 % of a core → 1.1 % and 0.8 % (two runs); one vault 1.2 % → 0.2 %.

## Alternatives turned down

- **No scan at all where events work:** a folder the watcher could not add a watch for (the
  system's limit of watches reached in a very large vault) is missed without any error; once a
  minute costs little.
- **A slower interval everywhere:** delays outside writes where they arrive only through the scan
  (the reason the scan exists).
- **Deciding by a live check of the watcher** (write a file, see whether the event comes): the
  app's own writes always raise events, also on mounts where other machines' writes don't, so it
  proves nothing.
- **Windows' `GetDriveTypeW` now:** needs `windows-sys` as a direct dependency of vault-core and a
  Windows build to test on; left for later, Windows keeps today's behaviour.

## Conventions taken during the build

- The safety net is 60 s, the back-off's ceiling.
