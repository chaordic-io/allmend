---
title: Paths through a symlink are refused
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, sync]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.1]                  # the docs/SPEC.md section(s)
tests: [tests/vaultio/native.rs r_3_3_1_paths_through_a_symlink_are_refused]                  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 41 (2026-11-27): "Listing skips symlinks, but reads and writes by path follow them,
out of the vault": `read_note notes/key.md` with `notes/key.md -> ~/.ssh/id_rsa`, or the watcher
recording it, read a file outside the vault; a write to `shared/x.md` with `shared -> /etc` landed
outside it. Answer: "Take the recommendation" (product owner, 2026-11-27): "Refuse any path that goes
through a symlink, for reads, writes and the watcher." 

## Decision

`NativeFs` checks every segment of a path (`symlink_metadata`) before a read, existence check,
stamp, write, append, rename (both paths), removal or swap, and refuses a path with a symbolic link
(or a Windows junction) in any segment with `FsError::Symlink`. The vault's root folder itself may be
a link. The watcher and reconcile record nothing for such a path; sessions answer `invalid`; sync
leaves such a file out of a pull and reports it, as it does a file/folder clash. This settles R-3.3.1's
"never followed" (formerly assumed 2026-11-25).

## Alternatives turned down

- Keep following symlinks for reads and writes by path: reads and writes leave the vault.
- Follow symlinks only when the target resolves inside the vault root: more moving parts; users who
  need linked folders could later get an opt-in setting.

## Conventions taken during the build

- The check and the operation are separate system calls, so a link created between them is not
  caught; that needs another program with write access to the vault folder.
