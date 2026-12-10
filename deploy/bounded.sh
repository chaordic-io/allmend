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
  "${@:2}" &
  pid=$!
  (sleep "$1" && kill -TERM -- "-$pid") >/dev/null 2>&1 &
  watcher=$!
  status=0
  wait "$pid" 2>/dev/null || status=$?
  # The watcher still sleeping means the command ended by itself; stop the watcher, sleep included.
  if kill -TERM -- "-$watcher" 2>/dev/null; then
    exit "$status"
  fi
  exit 124
)
