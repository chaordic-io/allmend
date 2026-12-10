---
title: 'The gate''s shell scripts bound waits with deploy/bounded.sh, not GNU timeout'
date: 2026-12-10
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: [deploy/smoke.test.sh] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

A review finding (infra#1, 2026-12-10): `make check` runs `deploy/smoke.test.sh`, and both it and
`deploy/smoke.sh` called GNU `timeout`, which macOS does not ship (Homebrew's coreutils name it
`gtimeout`). On a developer's Mac the gate failed with "timeout: command not found"; CI runs the
gate only on Linux, so nothing caught it. The same class of problem was fixed earlier in
`scripts/case-check.test.sh` and `scripts/setup.test.sh`.

## Decision

The scripts bound their waits with `bounded <seconds> <command...>` from `deploy/bounded.sh`, pure
bash that runs on macOS's bash 3.2: it returns the command's status, or 124 (GNU timeout's status)
after killing the command's whole process group (monitor mode gives it one), so a child holding the
caller's `$(...)` open dies with it. A CI job (`smoke-test-macos`, macos-15) runs
`deploy/smoke.test.sh` so the macOS path is exercised. The example-config step of the smoke also
tells a failed `docker start` and a failed `docker wait` apart from a timeout, and removes the
migrate container in every case.

## Alternatives turned down

- Use `timeout` or `gtimeout`, whichever is on PATH: still fails on a Mac without Homebrew's
  coreutils, and `scripts/setup.sh` would have to install them (a dependency for one wait, E6).
- Install coreutils in `scripts/setup.sh` and check it as a prerequisite: same cost, and setup.sh
  would grow a platform-specific install for a few lines of bash.
- `perl -e 'alarm ...; exec ...'`: kills only the exec'd process, not its children, and exits 142
  rather than 124.
