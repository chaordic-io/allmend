# SPDX-License-Identifier: AGPL-3.0-or-later
# Sourced by deploy/smoke.sh and deploy/smoke.test.sh. macOS ships no GNU `timeout` (Homebrew's
# coreutils name it `gtimeout`), so the gate's scripts bound their waits with this instead.
# Bash 3.2 (macOS's /bin/bash) runs it.

# bounded <seconds> <command> [args...]: runs the command and returns its status, or returns 124
# (GNU timeout's status) after killing it, with every process it started, when it is still
# running after that many seconds. Monitor mode gives the command and the watcher process groups
# of their own, so a kill reaches a child holding the caller's `$(...)` open as well.
bounded() (
  set -m
  # The watcher marks a timeout before it kills: whether it is still running says nothing, as it
  # can still be exiting just after its kill on a loaded machine (seen 2026-12-23).
  mark=$(mktemp -d)
  "${@:2}" &
  pid=$!
  (sleep "$1" && : >"$mark/timed-out" && kill -TERM -- "-$pid") >/dev/null 2>&1 &
  watcher=$!
  status=0
  wait "$pid" 2>/dev/null || status=$?
  # Stop the watcher, sleep included, when the command ended by itself.
  # Either can fail (the watcher already gone after a timeout; `wait` reporting its TERM), and
  # the caller's errexit reaches this subshell, so neither may end it.
  kill -TERM -- "-$watcher" 2>/dev/null || true
  wait "$watcher" 2>/dev/null || true
  if [ -e "$mark/timed-out" ]; then
    status=124
  fi
  rm -rf "$mark"
  exit "$status"
)
