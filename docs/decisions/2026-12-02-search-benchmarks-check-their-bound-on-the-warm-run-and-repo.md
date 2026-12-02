---
title: Search benchmarks check their bound on the warm run and report the first
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [search, tests]        # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.28, R-3.2.29, R-3.2.48]  # the docs/SPEC.md section(s)
tests:                       # the tests that pin it
  - crates/vault-core/src/session/tests/pdfs.rs scale_r_3_2_48_search_with_a_thousand_pdfs_and_fifty_thousand_pages
  - crates/vault-core/src/search/tests.rs scale_r_3_2_29_search_is_fast_at_ten_thousand_notes
  - crates/test-support/src/bench.rs
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

`make check` failed on 2026-12-02 in `make scale`: the R-3.2.48 benchmark's first search
(`topic42`) took 127.7 ms against the 50 ms bound; it normally takes 4.5–5 ms, and every other
search of the same run was normal (`invoice3` 31.5 ms). Two reruns passed.

## Decision

The scale benchmarks of search (R-3.2.29, R-3.2.48, R-3.2.28's 50 ms) run every query twice,
through `test_support::bench::first_and_warm`: the bound is checked on the second (warm) run, the
first run is printed beside it, and the two must answer the same. The spec's bound is on the work
the code does; the first call of a code path in a process can also wait on the operating system.

Evidence for the cause, measured with instrumentation (since removed):

- Nothing in the code does extra work on the first search after a PDF pass: the session's lock
  and `ensure_engine` take microseconds (the index is not dirty, so no commit), the reader is
  reloaded inside `Engine::commit` (`ReloadPolicy::Manual`), never on the search path, and the
  merge thread is idle by the time of the first search. A full merge of all 12 segments started
  just before the searches cost them under 1 ms. 24 busy loops on 16 cores doubled every
  search alike (`topic42` 10 ms, `invoice3` 70 ms); they do not single out the first.
- Evicting the test binary from the page cache (`posix_fadvise(DONTNEED)` on `/proc/self/exe`)
  just before the first search reproduces it: 8–10 major page faults in the searching thread and
  `topic42` at 57–70 ms, the searches after it normal; without the eviction it has no major
  fault. The machine shows heavy memory and IO pressure from parallel builds
  (`/proc/vmstat`: hundreds of thousands of direct reclaims and compaction stalls;
  `/proc/pressure/io` full stalls), which pushes the binary's pages out between tests.

## Alternatives turned down

- A bound on the first run as well: it measures the disk and the other processes on the
  machine, so it fails at random on a busy machine whatever the code does.
- The minimum of several runs: hides whether a first run answers the same; the warm run and the
  equality check say more with one extra run.
- Pre-faulting or warming the search code in the product after a commit: the wait is the
  operating system's paging of our binary, which a user's first search after start may meet
  too and which no work after a commit avoids.

## Tried and abandoned

- Waiting for Tantivy's merge threads at the end of a PDF pass: no merge was running at the first
  search, and a forced one did not slow it.
