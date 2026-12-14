#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# scripts/check-jobs.sh: a small machine (CI's 4-core runner) runs the checks one at a time.
set -eu
here=$(dirname "$0")
fail() { echo "check-jobs.test: $1" >&2; exit 1; }
for pair in 1:1 2:1 4:1 7:1 8:4 12:6 16:8 64:8; do
  cores=${pair%%:*} want=${pair#*:}
  got=$(sh "$here/check-jobs.sh" "$cores")
  [ "$got" = "$want" ] || fail "$cores cores: $got jobs, want $want"
done
if sh "$here/check-jobs.sh" four 2>/dev/null; then fail "accepted a word for cores"; fi
mine=$(sh "$here/check-jobs.sh")
case $mine in '' | *[!0-9]*) fail "no number for this machine: $mine" ;; esac
[ "$(taskset -c 0-3 sh "$here/check-jobs.sh")" = 1 ] || fail "4 usable cores: not one at a time"
echo "check-jobs.test: ok"
