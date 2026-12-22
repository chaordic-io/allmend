#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# How many checks the gate runs side by side on this machine (`make check`'s first pass, and
# scripts/coverage.sh's test programs): half its cores, at most 8; one at a time below 8 cores.
# CI's 4-core runner ran 8 at once and slowed so far that app tests passed their 5 s limit and a
# timed-out test acted on the next one's page (2026-12-14; decision
# 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone).
# Usage: check-jobs.sh [cores]   (default: the cores this process may use, `nproc`; where there is
# none, as on macOS, the online cores from `getconf` or `sysctl`)
set -eu
usable_cores() {
  nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || true
}
cores=${1:-$(usable_cores)}
case $cores in '' | *[!0-9]*) echo "check-jobs: not a number of cores: $cores" >&2; exit 2 ;; esac
if [ "$cores" -lt 8 ]; then
  echo 1
elif [ $((cores / 2)) -gt 8 ]; then
  echo 8
else
  echo $((cores / 2))
fi
