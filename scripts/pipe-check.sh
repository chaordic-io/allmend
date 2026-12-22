#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Readers that stop early, at the end of a pipe that runs under `pipefail` (`make pipe-check`, part
# of `make check`): `grep -q` (and `--quiet`, `--silent`, `-m`) and `head` exit at their first
# lines and close the pipe, and a writer with more to write then fails on it ("tar: stdout: write
# error", SIGPIPE); `pipefail` makes the whole step fail. Whether it fails depends on how much was
# left to write, so it fails at random: the release's notices check (`dpkg-deb -c … | grep -q`)
# did, 2026-12-19. GitHub's bash steps run with `-o pipefail`, so every workflow is checked, and
# every script that sets it. Write `grep … >/dev/null` instead: it reads its whole input.
# Usage: pipe-check.sh [repo].
set -eu
cd "${1:-.}"
files=$( { ls .github/workflows/*.yml 2>/dev/null || true; grep -l 'pipefail' scripts/*.sh deploy/*.sh 2>/dev/null || true; } | grep -v '\.test\.sh$' || true)
[ -n "$files" ] || exit 0
# A grep's flags anywhere up to the end of its command (`grep -e x -q`), with a count stuck to
# them (`-m1`, `--max-count=1`), up to a `)` that ends a command substitution.
# shellcheck disable=SC2086 # one word per file: the paths have no spaces
found=$(grep -nE '\|[[:space:]]*(grep[^|;&)]*[[:space:]](-[A-Za-z]*[qm][A-Za-z0-9]*|--quiet|--silent|--max-count(=[0-9]+)?)|head)([[:space:]]|$)' $files || true)
if [ -n "$found" ]; then
  echo "$found" >&2
  echo "pipe-check: a reader that stops early ends a pipe under pipefail; read the whole input (grep … >/dev/null)" >&2
  exit 1
fi
