---
title: 'Writers also take a lock directory with a lease, so the write lock holds across VM mounts'
date: 2026-11-30
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, sync]         # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.7, R-3.3.5, R-3.3.6]
tests:
  - crates/vault-core/src/vault/fs/lease/tests/race.rs (r_3_3_7_writers_on_two_kernels_without_exchange_lose_nothing; legacy_lock_loses_adds_across_kernels, ignored, measures the old failure)
  - crates/vault-core/src/vault/fs/lease/tests.rs (r_3_3_7_lock_folder_excludes_threads_and_processes, r_3_3_7_killed_holder_is_broken_after_the_lease, r_3_3_7_killed_holder_on_this_kernel_is_broken_at_once, r_3_3_7_empty_or_unreadable_folders_are_broken_after_the_lease, r_3_3_7_two_breakers_at_once_break_it_once, r_3_3_7_lost_lock_writes_nothing, r_3_3_7_a_hold_without_beats_for_half_the_lease_writes_nothing, r_3_3_7_lost_lock_is_a_conflict_and_retried, r_3_3_7_lost_lock_in_a_merge_an_undo_and_a_claim_is_a_conflict, r_3_3_7_lost_lock_between_a_case_renames_steps_puts_the_files_back, r_3_3_7_a_rename_back_goes_through_a_lost_lock_and_never_replaces, r_3_3_7_beats_keep_a_long_hold, the properties of the stat parser, the owner record, the fingerprint and the staleness watch)
  - crates/vault-core/tests/vaultio/lock_perf.rs (ignored: the measurement)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-30: "Build the lock that works across vm mounts. We don't want data
loss."

Spike 7 (agents in the app, step 7) found that writers serialise on `flock` of
`.allmend/local/write.lock`, and that on Docker Desktop (macOS, Windows, and Linux too, which runs
a VM) the host app's lock and the container agent's lock very likely do not exclude each other.
On FUSE (VirtioFS, gRPC FUSE) the kernel keeps `flock` and POSIX locks local to the VM unless the
file server offers `FUSE_FLOCK_LOCKS`/`FUSE_POSIX_LOCKS` (Linux `fs/fuse/inode.c`, `file.c`).
QEMU's 9P server answers lock requests without locking ("that too ignored currently",
`hw/9pfs/9p.c`), and 9P refuses `renameat2`'s flags. The compare-and-swap then falls back to
check-then-rename. The spike reproduced it on Linux (`flock` made a no-op by `LD_PRELOAD`,
`renameat2` failing with `EINVAL` through seccomp): one add in 80 was lost while the CLI reported
success (experiment F).

## Decision

Every writer that goes through vault-core's native storage takes, inside the kernel lock, a lock
folder too (R-3.3.7). The code is in `crates/vault-core/src/vault/fs/lease/` and is used by
`NativeFs::with_lock`.

- **Where.** `.allmend/local/write.lock.d/`. Nothing under `.allmend/local/` is listed, synced or
  watched (`is_unlisted`, `is_watch_ignored`), so lock churn makes no change events and never
  reaches another device.
- **Taking it.** `mkdir` makes the folder. The file server carries it out on every mount type, so
  of two writers on two kernels only one makes it. The maker creates `owner-<token>.json` with
  `O_EXCL`, then lists the folder. It holds the lock only if its record is the only entry;
  otherwise it deletes its own and waits. Two writers whose folders were made and removed in
  turn can then never both hold. The record holds a 128-bit random token (one per hold), the pid
  and, on Linux, the boot id, the pid namespace and the process start time.
- **Waiting.** Waiters poll at 1 ms, doubling to 50 ms. They wait for as long as the holder keeps
  changing the folder, with no timeout, as `flock` waits today. So the exit codes and MCP errors
  stay the same: no new "lock timeout" error exists.
- **Staleness and clock skew.** A waiter takes the folder's names and contents as one
  fingerprint and times it with its own monotonic clock. A fingerprint unchanged for the lease
  (10 s) is stale. No timestamp written on another machine is ever compared with this one's
  clock. On Linux, a record that names this kernel and this pid namespace is stale at once when
  `/proc/<pid>/stat` is gone, is a zombie or shows another start time. This avoids the 10-second
  wait after a crash on the same machine.
- **Renewal.** One background thread per process (`vault-lock-beat`) raises the beat counter of
  every held record once a second. It writes through the handle the holder opened, so a beat
  never lands in another holder's record. A failed beat write does not count as a beat. A beat,
  and the record when it is made, is synced (`sync_data`) before it counts, so a mount that
  caches writes (FUSE, virtiofs) cannot keep it from the other kernel while the holder believes
  it renewed (review finding vault-core-vault-history#3: one fsync a second per hold).
- **Breaking.** The waiter deletes the records it saw by name, then removes the folder if it is
  empty. A record's name belongs to one hold only, so a later holder's record is never touched.
  Of several breakers only one deletes it; the others get `NotFound`. Anyone may remove an empty
  folder at any time: a maker that finds its folder gone before its record is in it gets
  `NotFound` and starts again.
- **Lease lost.** Before each write that replaces content (a swap, a rename, a removal, or
  `write_atomic` over an existing file), the holder checks two things: its record still exists,
  and its last beat was within half the lease (5 s). If either fails, the write fails with
  `FsError::LockLost` and nothing is written. Moving a file back to where this writer found it
  (a case-only rename's put-back from its temporary name, `Fs::rename_back`) is not checked: it
  never replaces a file, and refusing it would leave the file under a temporary name (review
  finding vault-core-vault-history#1); a folder's case rename that lost its lock is a conflict
  too. New files (history blobs, named by their content)
  and history appends are not checked, so a write that has swapped still gets its record.
  `Vault::write`, `write_merge`, `rename` and undo turn `LockLost` into `WriteOutcome::Conflict`
  with the file as it is now. `write_with_retry` and claims count it as a conflicting attempt
  and retry under the lock again; a claim decides again on the current text (R-3.3.6). The check
  is per thread: `with_lock` marks the thread as the holder, so writes outside the lock are not
  checked, as before.
- **The check-then-rename fallback needs no extra guard.** Its window was only ever a risk
  between two writers that both believed they held the lock. With the lock folder, vault-core
  writers on any mount are serialised. The lease check runs just before the rename, so a holder
  that lost its lock never renames. The window that remains is the one R-3.3.7 already describes
  for other programs (editors, sync tools), as on Windows today.
- **Platforms.** Linux, Android, macOS, iOS and Windows all use the same code, with `std::fs`
  only and no `unsafe`. The pid check exists on Linux and Android only; elsewhere a crashed
  holder is broken after the lease. On Windows a folder whose record is open cannot be emptied,
  so release first closes the record and retries `remove_dir` a few times. Breaking treats a
  `PermissionDenied` delete (a record still open) as "still in use". WASM and the server's
  storage are not affected: the change lives in the native adapter behind `Fs::with_lock`, whose
  contract now states that a write inside it fails with `LockLost` rather than run once the lock
  may have passed to another writer.

**Safety rests on two bounds, which are stated in the spec.** First, a waiter's view of the
record is at most a few seconds stale. The 10-second lease and the 5-second write cutoff leave
about 4 seconds for caching by a FUSE or 9P client (verify on Docker Desktop for macOS and on
WSL 2). Second, a holder does not stall for a whole lease in the microseconds between its check
and its rename. This is the usual limit of a lease without fencing tokens, which no file server
offers.

**Measured** on this machine (btrfs, release build, the median of 500 runs, before and after
interleaved five times; `tests/vaultio/lock_perf.rs`):
- An empty `with_lock`: 2.4–3.7 µs before, 42–63 µs after.
- A single `Vault::write`: 2.64–2.87 ms before, 2.60–3.20 ms after. The difference is within the
  noise, at most about 0.1 ms.
- 1,000 sequential captures through the session API: 7.01–11.5 s before, 7.36–14.7 s after. The
  best runs, 7.01 s against 7.36 s, give about +0.35 ms (5 %) per capture. The outliers came
  from another agent's builds running at the same time.

**Old against new**, from the regression test: two processes with three sessions each, 30 adds
and 20 claims of the same 20 tasks per session, `flock` off, no exchange. The old lock is kept
as a test-only switch.
- Old lock, 10 rounds without a pause: every round damaged. 448 of 1,800 adds were lost (the
  session reported "the new task is not indexed"), 18 of 200 claims had two winners, and history
  had 3,932 records whose `before` was not the previous `after`.
- Old lock, 10 rounds with a 1 ms pause inside the check-then-rename: every round damaged. 986 of
  1,800 adds were lost and 114 of 200 claims had two winners.
- New lock, the same test repeated 25 times (50 rounds, with and without the pause, some while
  other builds loaded the machine): nothing lost, one winner per claim, no chain breaks, no
  errors.

The spike's own experiment F was run again with the real CLI: two containers on one Podman
volume, `flock` a no-op through `LD_PRELOAD`, and `renameat2` failing with `EINVAL` through
seccomp, 40 adds and 20 claims per side, three rounds per binary.
- The old binary lost adds in two rounds (1 of 80 each, with the CLI reporting success) and
  had 23 claim wins for 20 tasks in two rounds.
- The new binary had 80 of 80 adds, exactly 20 claim wins, and 126 valid history lines in
  every round.

## Alternatives turned down

- **Warn only** (the spike's Q-7.1 recommendation until this shipped). It keeps the data loss.
  The owner asked for the lock that works.
- **Pause the app's writes while a sandboxed writer is live** (proposal agents-in-the-app §3.4.4,
  option (i)). It stalls the app, and its Agents view, while an agent works. It depends on
  presence being written and fresh, and it does nothing about two sandboxed writers, or an agent
  and the CLI on the host.
- **`fcntl`/OFD locks instead of or besides `flock`.** They take the same path as `flock`: FUSE
  keeps them VM-local unless the server offers `FUSE_POSIX_LOCKS` (virtiofsd has it off by
  default), and 9P sends them to a server that ignores them. OFD locks are Linux-only, and
  classic POSIX locks drop when any descriptor of the file closes.
- **A lock server or daemon** (a socket the app listens on). It adds a moving part on every
  platform, has to reach across the VM's network boundary, and does nothing when the app is not
  running.
- **An `O_EXCL` lock file with a lease** (proposal §3.4.4 option (ii) as written). It has the
  same atomicity as `mkdir` but leaves no room for a record that is deleted by name: breaking it
  would have to delete or rename the shared name, which is the ABA problem below.

## Tried and abandoned

- **Breaking by renaming the whole lock folder** to a name of the breaker's own, checking what
  it took and putting it back if it was not the stale one (the spike's first sketch). The test
  `r_3_3_7_two_breakers_at_once_break_it_once` failed with it: a second breaker that had judged
  the same holder stale renamed away the *new* holder's folder (the folder's name is reused
  across holds). A third writer then made one before the put-back, and two holders ran at once.
  Deleting the stale record by its per-hold name removes that reuse.

## Conventions taken during the build

- The timings: a 10 s lease, a 1 s beat, writes refused 5 s after the last beat, polling from 1 ms
  doubling to 50 ms.
- Test switches (`Seams`: kernel lock off, lock folder off, short leases, a pause inside the
  check-then-rename, a hook before each checked write) are `#[cfg(test)]` and do not exist in
  any non-test build. The regression test and the two-process tests run in the crate's own unit
  test binary, which starts itself again as the second process.
