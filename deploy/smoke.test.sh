#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The self-hosting smoke's own test (`make smoke-test`, part of `make check`; the smoke itself needs
# Docker and the image, and runs as `make smoke`): with a fake `docker`, the example-config step
# finishes when the container has exited even if an attach would never return (Podman 5.7 behind
# the Docker API, 2026-12-09), fails naming the exit code, and fails rather than hangs when the
# container never stops, and names a failed `docker start` or `docker wait` as such, removing the
# container either way; and that the image must carry its THIRD-PARTY-NOTICES.txt listing the
# server's crates and the web app's packages. The fake fails `compose up`, so each run stops right
# after that step. Also that the image's stages take turns with the crate registry cache.
# Needs no GNU `timeout`, which macOS does not ship (deploy/bounded.sh).
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=deploy/bounded.sh
. "$here/bounded.sh"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
fail() { echo "smoke.test: $*" >&2; exit 1; }

mkdir -p "$dir/bin"
cat >"$dir/bin/docker" <<'FAKE'
#!/usr/bin/env bash
echo "$*" >>"$FAKE_CALLS"
case "$1" in
  create) echo fakecid ;;
  # Copying out of the container: the image's notices, unless this run's image has none.
  cp)
    case "$2" in
      *:/usr/share/doc/*) [ "$FAKE_NOTICES" = missing ] && exit 1; printf '%s\n' "$FAKE_NOTICES" >"$3" ;;
    esac ;;
  rm) ;;
  start) if [ "$2" = -a ]; then sleep 600; fi; if [ "$FAKE_EXIT" = start-fails ]; then exit 125; fi ;;
  wait)
    case "$FAKE_EXIT" in
      never) sleep 600 ;;
      wait-fails) echo "Error: no such container" >&2; exit 3 ;;
    esac
    echo "$FAKE_EXIT" ;;
  logs) echo "fake migrate log" ;;
  compose) echo "compose is not faked" >&2; exit 1 ;;
  *) exit 1 ;;
esac
FAKE
chmod +x "$dir/bin/docker"

# The notices the fake image carries, by default: a server crate and a web app package listed.
NOTICES='- tokio 1.0.0 (MIT)
- react 19.3.1 (MIT)'
# run <container exit> <wait seconds> [notices]: the smoke's exit status and output, bounded at
# 30 s; the fake's calls are in $dir/calls.
run() {
  status=0
  : >"$dir/calls"
  out=$(bounded 30 env FAKE_EXIT="$1" FAKE_NOTICES="${3:-$NOTICES}" FAKE_CALLS="$dir/calls" SMOKE_WAIT_SECONDS="$2" PATH="$dir/bin:$PATH" \
    bash "$here/smoke.sh" fake:image 2>&1) || status=$?
  [ "$status" -ne 124 ] || fail "smoke hung with exit '$1': $out"
}
# removed: the migrate container was removed.
removed() { grep -qx "rm -f fakecid" "$dir/calls"; }

run 0 300
echo "$out" | grep -q "compose up" || fail "a container that exited 0 did not pass the config step: $out"

# The image's THIRD-PARTY-NOTICES.txt (R-3.8.19): missing, or without the server's crates or the
# web app's packages, fails the smoke before anything starts.
run 0 300 missing
echo "$out" | grep -q "the image has no /usr/share/doc/allmend-server/THIRD-PARTY-NOTICES.txt" || fail "missing notices not reported: $out"
echo "$out" | grep -q "compose up" && fail "went on without notices: $out"
run 0 300 '- react 19.3.1 (MIT)'
echo "$out" | grep -q "does not list the server's crates" || fail "notices without the server's crates not reported: $out"
run 0 300 '- tokio 1.0.0 (MIT)'
echo "$out" | grep -q "does not list the web app's npm packages" || fail "notices without the web app's packages not reported: $out"

run 2 300
echo "$out" | grep -q "migrate exited 2: fake migrate log" || fail "exit 2 not reported: $out"
echo "$out" | grep -q "compose up" && fail "went on after exit 2: $out"

run never 2
echo "$out" | grep -q "migrate exited no exit within 2s" || fail "a container that never stops not reported: $out"
removed || fail "a container that never stops was not removed"

run start-fails 300
echo "$out" | grep -q "migrate exited ? (docker start failed): fake migrate log" || fail "a failed start not reported: $out"
grep -q "^wait " "$dir/calls" && fail "waited for a container that did not start"
removed || fail "a container that did not start was not removed"

run wait-fails 300
echo "$out" | grep -q "migrate exited ? (docker wait failed with status 3): fake migrate log" ||
  fail "a failed wait not reported as such: $out"
echo "$out" | grep -q "no exit within" && fail "a failed wait reported as a timeout: $out"
removed || fail "a container whose wait failed was not removed"

# bounded: a command that outlives its bound is a timeout (124) even when the watcher is still
# exiting after its kill, as on a loaded machine (2026-12-23). This kill lingers after killing.
(
  kill() { builtin kill "$@"; s=$?; sleep 1; return "$s"; }
  status=0
  bounded 1 sleep 30 || status=$?
  [ "$status" -eq 124 ] || fail "a timeout with a lingering watcher reported as $status"
) || exit 1
status=0
bounded 30 sh -c 'exit 7' || status=$?
[ "$status" -eq 7 ] || fail "a command that ended by itself reported as $status, not its own 7"

# bounded as a bare statement under errexit: stopping the watcher (its kill, its `wait` reporting
# the TERM) never ends the call, so a command that succeeds returns 0 and the caller goes on.
bare=$(bash -c 'set -eu; . "$1"; bounded 5 true; echo ok' _ "$here/bounded.sh" 2>&1) || true
[ "$bare" = ok ] || fail "a bare bounded call under set -e did not return 0: $bare"

# The image's stages run side by side (BuildKit), and cargo's lock on the registry is in CARGO_HOME,
# outside the cache mount: with a shared mount two `cargo install`s unpacked one crate at once and
# the v0.2.0 release's image failed ("failed to open .../regex-automata-0.4.18/.cargo-ok: File
# exists", 2026-12-29). Every mount of the registry is `sharing=locked`.
dockerfile="$here/allmend-server/Dockerfile"
mounts=$(grep -c -- '--mount=type=cache,target=/usr/local/cargo/registry' "$dockerfile")
[ "$mounts" -gt 0 ] || fail "the Dockerfile mounts no crate registry cache"
unlocked=$(grep -- '--mount=type=cache,target=/usr/local/cargo/registry' "$dockerfile" | grep -v -c -- ',sharing=locked' || true)
[ "$unlocked" = 0 ] || fail "$unlocked of the Dockerfile's $mounts registry cache mounts are not sharing=locked"

echo "smoke.test: ok"
