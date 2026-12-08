---
title: The CLI runs on a thread with an 8 MiB stack on every OS
date: 2026-12-08
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [cli]                  # one or two of the spec's areas, e.g. invoicing
spec: ["3.3"]                # the docs/SPEC.md section(s)
tests:
  - crates/vault-cli/tests/cli.rs (every_command_runs_within_windows_one_mib_main_thread_stack)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

CI's cli-windows job (2026-12-08): all 78 tests of `crates/vault-cli/tests/cli.rs` failed with
"thread 'main' has overflowed its stack", `allmend --help` included. Windows gives a program's
main thread 1 MiB of stack, Linux and macOS 8 MiB. In the debug build the tests run, clap's derived
`augment_subcommands` for `cli::Command` reserves 942 KiB in one frame (measured from the binary's
stack probes), and the nested subcommands' frames add more; each new command had grown it. The
release build needs about 110 KiB, so shipped binaries were not affected. It went unseen because
the job's earlier unit-test failure (the credentials read-back) stopped it before this test binary.
Reproduced on Linux with `ulimit -s 1024`.

## Decision

`main` starts one thread with an 8 MiB stack (Linux's default for a main thread), named `main` so
panics read as before, and runs the whole CLI on it; a panic is resumed on the real main thread,
and a thread that cannot start is "error: cannot start: …" with exit 1. Every OS then gives the CLI
the same room. The regression test runs `--help`, `init`, `add` and `ls` under `ulimit -s 1024`.

## Alternatives turned down

- **A linker flag for the Windows main stack** (`/STACK` through a build script): per linker
  (MSVC and GNU spell it differently) and Windows only, so Linux tests could not reproduce it.
- **Splitting `cli::Command` into nested groups** to shrink the derived function: changes the
  command line people and agents use.
- **Building the parser by hand (clap's builder API)** to avoid the derive's frame: a large rewrite
  of a tested surface for a problem one thread solves.
- **Optimising the test build** (`opt-level` for dev): slower builds and different debug behaviour
  for every crate, and the next large command could cross the line again.
