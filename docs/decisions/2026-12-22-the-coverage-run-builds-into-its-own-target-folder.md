---
title: The coverage run builds into its own target folder
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [tooling]              # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: [scripts/coverage.test.sh, crates/test-support/src/server.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/19            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/19: `make coverage` failed once on 2026-12-22 with "Error 123" (a test program
failed) while other cargo builds ran in the same tree (file-lock waits), and passed on later runs.
Looking for the cause showed that `scripts/coverage.sh` built its instrumented test programs in
`target/debug`, the folder every `cargo test` and `cargo build` in the tree uses:

- its `cargo llvm-cov clean --workspace` deleted the test programs of a `cargo test` running
  beside it (shown: three syncclient loops beside a coverage run failed every run after the first
  with "not found"; with the change, twelve runs beside one passed);
- a build beside it, of the same package with other sources (another change's tests in the same
  tree), writes the same program paths, so a program the coverage run was running or about to run
  could be missing or another build's uninstrumented program; a missing program fails the run
  with exactly that "Error 123";
- cargo does not count `RUSTC_WRAPPER` (which `cargo llvm-cov show-env` sets, and which
  instruments every workspace crate) in its fingerprint, so a `cargo test` after a coverage run ran
  the instrumented programs it left.

The same wrapper reached `crates/test-support`'s build of `allmend-server` (it removed only
`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS` and `LLVM_PROFILE_FILE`): after any change to the server, a
coverage run built it instrumented into `target/allmend-server-e2e`, and it stayed so for every
later run (shown by building under `show-env` and finding the profiling runtime in the binary).

## Decision

- `scripts/coverage.sh` sets and exports `CARGO_TARGET_DIR=<root>/target/coverage` before
  `cargo llvm-cov show-env`, so its build, its `clean`, its profiles and its report are in a folder
  no other cargo run in the tree uses (as `make coverage`'s shell run already used
  `target/coverage-app`). `scripts/coverage.test.sh` pins it.
- `crates/test-support` builds `allmend-server` without `RUSTC_WRAPPER`,
  `RUSTC_WORKSPACE_WRAPPER` and every `*CARGO_LLVM_COV*` variable, besides the three it removed
  already; `server::tests::the_server_is_built_without_the_test_runs_build_settings` pins it.
- An `allmend-server` that exits before it is ready (other than on a taken port) or never becomes
  ready now leaves a report in `target/allmend-server-failures/`, named in the panic: the test, the
  test program, whether the binary was replaced by another build since the test process built it,
  the config, stdout and the log. The syncclient failure of 2026-12-22 (r_3_3_72) could not be
  reproduced (24 suite runs under CPU load, 12 beside a coverage run, 3 combined
  `cargo test -p vault-core -p vault-wasm` runs beside a cold workspace build, 1421 starts of the
  binary while it was rebuilt five times), so the next one names itself.

## Alternatives turned down

- Retrying a coverage program or a server start that failed: hides the cause; the brief and
  CLAUDE.md rule it out.
- Running the coverage programs one at a time, or the gate's checks one at a time: slower on every
  gate, and does not stop a build outside the gate (another change's tests) from replacing them.
- A private copy of the e2e server binary per test process (so a rebuild by another process can't
  change it mid-run): about 640 MB copied per test program, or hard links that need clean-up;
  no failure was traced to a replaced binary, so the report says when it happens instead.
- Leaving the wrapper and setting `LLVM_PROFILE_FILE` for the server: an instrumented server is
  slower and writes profiles nobody reads; the e2e server is meant to be the plain build.

## Conventions taken during the build

- The coverage build's folder is `target/coverage` (disk: one more debug build of the workspace).
