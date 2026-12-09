---
title: The desktop reads the remembered vaults at once and reads across vaults in parallel
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.33, R-3.2.48, R-3.6.154]
tests:
  - app/src-tauri/src/core.rs (work_on_several_vaults_runs_at_once_in_their_order, startup_opens_read_the_vaults_at_once_and_start_the_pdf_scans_after)
  - app/src-tauri/tests/core_bridge.rs (scopes_read_one_vault_or_merge_all, r_3_6_33_mounted_folders_are_remembered_and_reopened, r_3_6_33_a_remembered_link_gives_way_to_its_vault)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-09, on lag with several large vaults open (see
docs/decisions/2026-12-09-the-folder-scan-runs-at-the-interval-only-where-the-watcher-.md).
Measured (`make perf`, `scale:` cases, release desktop build): Today's first rows 0.81 s after
start with one large vault, 4.64 s with five; `Vaults::restore` opened them one after another,
about 0.8 s each, and each vault's PDF scan started as soon as it was open, beside the next open.
Every read over "All vaults" (`query_tasks`, `suggest`, `search`, `history`, `list_agents`,
`sync_conflicts`, …) also went through the vaults one after another.

## Decision

- **Startup:** the remembered vaults' folders are worked out in order, each vault once; their
  sessions and watchers are then made at once, one thread per vault (`Vaults::prepare` under
  `in_parallel`), and made open one by one in the remembered order (`Vaults::register`), so the
  list, the remembered order, unavailable folders and aliases are exactly as a serial open leaves
  them.
- **PDF scans wait for the startup opens:** a vault opened while the startup opens run gets its PDF
  scan when they end (`Starting`'s drop); one opened later at once, as before.
- **Reads across vaults run at once** (`Vaults::each`): one thread per vault in scope, each under
  its own vault's lock, the answers in the scope's order, so every merge sees what it saw before;
  the first error in vault order is the one returned. Writes across vaults (`set_reads_enabled`,
  `forget_reads`) keep going one vault after another.
- One vault in scope runs on the calling thread (no thread is started).

## Measured after

`make perf` `scale:` (release desktop, PERF_ASSERT=0, 2026-12-09): Today's first rows with five
vaults 4.64 s → 1.50 s and 1.52 s (two runs); one vault 0.81 s → 0.82 s. An outside change in
another vault with "All vaults" chosen: the core's time 231 → 167 ms, 20 changes 454 → 137 ms (with
the UI's own changes of the same day in the build).

## Alternatives turned down

- **A thread pool (rayon):** a new dependency for at most a handful of vaults; scoped threads cost
  microseconds per call against reads of milliseconds.
- **Opening in parallel and listing in completion order:** would change which vault comes first
  (where new things go) from start to start.
- **Starting the PDF scans later still (after the first page shows):** the shell can't see the
  UI's first page; the end of the startup opens is the first point all vaults are ready.

## Conventions taken during the build

- The web build opens its vaults from the UI one call at a time; nothing changed there (its core
  runs on the page's one thread).
