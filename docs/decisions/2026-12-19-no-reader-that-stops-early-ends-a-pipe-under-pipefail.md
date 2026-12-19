---
title: 'No reader that stops early ends a pipe under pipefail'
date: 2026-12-19
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [tooling]              # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: [scripts/pipe-check.test.sh]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-19: "Set third party notices keeps failing in the ubuntu release flow",
with the log: `dpkg-deb -c "$OUT"/deb/*.deb | grep -q '/THIRD-PARTY-NOTICES\.txt$'` ended in
"tar: stdout: write error", "dpkg-deb: error: tar subprocess returned error exit status 2". The
notices were in the package: `grep -q` exits at its first match and closes the pipe, `tar` still
had the rest of the listing to write and failed on the closed pipe, and GitHub's bash steps run
with `-o pipefail`, which fails the step for any failing part of a pipe. How much was left to
write after the match decides whether it fails, so it failed at random.

## Decision

- At the end of a pipe that runs under `pipefail`, a reader reads its whole input: `grep … >/dev/null`
  instead of `grep -q`, `sed -n 1p` instead of `head -n1`.
- `make pipe-check` (scripts/pipe-check.sh, in `make check`'s parallel pass) fails on `| grep -q`,
  `--quiet`, `--silent`, `-m` and `| head` in every workflow and in every script that sets
  `pipefail`. Its test (scripts/pipe-check.test.sh) also shows the failure itself: under
  `pipefail`, a long writer into `grep -q` fails, and into `grep >/dev/null` it doesn't.
- Fixed: release.yml's notices check (deb and AppImage), the static CLI check (`file`, `ldd`, `ls`)
  and deploy/smoke.sh (`field`, the changes listing, the server's logs).

## Alternatives turned down

- Turning `pipefail` off in those steps: it would also hide a failing `dpkg-deb` or `find`.
- `|| true` after the pipe: the same, and the check would pass without the notices.
- Writing the listing to a file and grepping the file: correct, but a temporary file per check
  where reading the whole pipe does the same.
