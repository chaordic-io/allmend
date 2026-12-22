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
# Where a process can be held to fewer cores (Linux's taskset; macOS has none), it counts those.
if command -v taskset >/dev/null 2>&1; then
  [ "$(taskset -c 0-3 sh "$here/check-jobs.sh")" = 1 ] || fail "4 usable cores: not one at a time"
fi
# Without nproc (macOS), the online cores are counted instead.
bin=$(mktemp -d)
trap 'rm -rf "$bin"' EXIT
for tool in sh getconf sysctl; do
  found=$(command -v "$tool" 2>/dev/null || true)
  [ -z "$found" ] || ln -s "$found" "$bin/$tool"
done
nonproc=$(PATH="$bin" "$(command -v sh)" "$here/check-jobs.sh")
case $nonproc in '' | *[!0-9]*) fail "no number without nproc: $nonproc" ;; esac
echo "check-jobs.test: ok"
