#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The self-hosting smoke's own test (`make smoke-test`, part of `make check`; the smoke itself needs
# Docker and the image, and runs as `make smoke`): with a fake `docker`, the example-config step
# finishes when the container has exited even if an attach would never return (Podman 5.7 behind
# the Docker API, 2026-12-09), fails naming the exit code, and fails rather than hangs when the
# container never stops. The fake fails `compose up`, so each run stops right after that step.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
fail() { echo "smoke.test: $*" >&2; exit 1; }

mkdir -p "$dir/bin"
cat >"$dir/bin/docker" <<'FAKE'
#!/usr/bin/env bash
case "$1" in
  create) echo fakecid ;;
  cp|rm) ;;
  start) if [ "$2" = -a ]; then sleep 600; fi ;;
  wait) if [ "$FAKE_EXIT" = never ]; then sleep 600; fi; echo "$FAKE_EXIT" ;;
  logs) echo "fake migrate log" ;;
  compose) echo "compose is not faked" >&2; exit 1 ;;
  *) exit 1 ;;
esac
FAKE
chmod +x "$dir/bin/docker"

# run <container exit> <wait seconds>: the smoke's exit status and output, bounded at 30 s.
run() {
  status=0
  out=$(FAKE_EXIT="$1" SMOKE_WAIT_SECONDS="$2" PATH="$dir/bin:$PATH" timeout 30 bash "$here/smoke.sh" fake:image 2>&1) || status=$?
  [ "$status" -ne 124 ] || fail "smoke hung with exit '$1': $out"
}

run 0 300
echo "$out" | grep -q "compose up" || fail "a container that exited 0 did not pass the config step: $out"

run 2 300
echo "$out" | grep -q "migrate exited 2: fake migrate log" || fail "exit 2 not reported: $out"
echo "$out" | grep -q "compose up" && fail "went on after exit 2: $out"

run never 2
echo "$out" | grep -q "migrate exited no exit within 2s" || fail "a container that never stops not reported: $out"

echo "smoke.test: ok"
