#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The target cleanup's own test (`make clean-stale-test`, part of `make check`), on a made-up
# target folder, never the real one: a unit, an incremental cache and a top-level folder nothing
# used for longer than --days go, whole; ones used within it stay, a unit counting as used when
# only its fingerprint was read; tools/ and e2e-locales/ stay however old; the programs at the top
# of a profile folder stay; old *.profraw go and fresh ones stay; the default is one day, a read
# counting within a day more (relatime moves access times only once a day); --all
# leaves only tools/ and e2e-locales/; --dry-run deletes nothing; bad
# arguments and a running cargo are refused with nothing deleted.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
fail() { echo "clean-target.test: $*" >&2; exit 1; }

# A fake pgrep: cargo runs when FAKE_CARGO is set.
mkdir -p "$dir/bin"
cat >"$dir/bin/pgrep" <<'FAKE'
#!/usr/bin/env bash
[ -n "${FAKE_CARGO:-}" ] && [ "$2" = cargo ]
FAKE
chmod +x "$dir/bin/pgrep"

OLD=202001010000
# old <path...>: read and written long ago.
old() { touch -a -m -t "$OLD" "$@"; }

# The script finds the repository root from its own folder: run a copy in a made-up repository.
repo="$dir/repo"
mkdir -p "$repo/scripts"
cp "$here/clean-target.sh" "$repo/scripts/"
t="$repo/target"
build() {
  rm -rf "$t" "$repo"/*.profraw
  for unit in debug/build/serde/aaaa111122223333 debug/build/serde/bbbb444455556666 \
              debug/build/tokio/cccc777788889999 release/build/serde/dddd000011112222; do
    mkdir -p "$t/$unit/fingerprint" "$t/$unit/out"
    echo x >"$t/$unit/fingerprint/lib-x"
    echo x >"$t/$unit/out/libx.rlib"
  done
  mkdir -p "$t/debug/incremental/serde-old" "$t/debug/incremental/serde-new" \
           "$t/llvm-cov-target/debug" "$t/tools/bin" "$t/e2e-locales"
  echo x >"$t/debug/incremental/serde-old/s"
  echo x >"$t/debug/incremental/serde-new/s"
  echo x >"$t/llvm-cov-target/debug/x"
  # A unit inside the old folder: counted with the folder, not again on its own.
  mkdir -p "$t/llvm-cov-target/debug/build/serde/eeee333344445555/fingerprint"
  echo x >"$t/llvm-cov-target/debug/build/serde/eeee333344445555/fingerprint/lib-x"
  echo x >"$t/tools/bin/tauri-driver"
  echo x >"$t/e2e-locales/de"
  echo x >"$t/debug/allmend"
  echo x >"$t/old.profraw"
  echo x >"$t/new.profraw"
  echo x >"$repo/default_old.profraw"
  # Long unused: one serde version, the tokio unit's outputs (its fingerprint was read lately),
  # an incremental cache, an old target folder, the tools, the locales, the program, a profraw.
  find "$t/debug/build/serde/aaaa111122223333" "$t/debug/build/tokio/cccc777788889999/out" \
    "$t/debug/incremental/serde-old" "$t/llvm-cov-target" "$t/tools" "$t/e2e-locales" \
    "$t/debug/allmend" "$t/old.profraw" "$repo/default_old.profraw" -exec touch -a -m -t "$OLD" {} +
  # The tokio unit: built long ago, its fingerprint read just now by a build that found it fresh.
  old "$t/debug/build/tokio/cccc777788889999/fingerprint/lib-x"
  touch -a "$t/debug/build/tokio/cccc777788889999/fingerprint/lib-x"
}
run() {
  status=0
  out=$(env PATH="$dir/bin:$PATH" bash "$repo/scripts/clean-target.sh" "$@" 2>&1) || status=$?
}
gone() { [ ! -e "$t/$1" ] || fail "$1 kept: $out"; }
kept() { [ -e "$t/$1" ] || fail "$1 deleted: $out"; }

build
run --days 7
[ "$status" -eq 0 ] || fail "a run failed: $out"
gone debug/build/serde/aaaa111122223333
kept debug/build/serde/bbbb444455556666
kept debug/build/tokio/cccc777788889999/out/libx.rlib
kept release/build/serde/dddd000011112222
gone debug/incremental/serde-old
kept debug/incremental/serde-new
gone llvm-cov-target
kept tools/bin/tauri-driver
kept e2e-locales/de
kept debug/allmend
gone old.profraw
kept new.profraw
[ ! -e "$repo/default_old.profraw" ] || fail "the root's old profraw kept"
echo "$out" | grep -q "freed .* in 5 paths" || fail "the summary does not count 5 paths: $out"

# A dry run lists what would go and deletes nothing.
build
run --dry-run
[ "$status" -eq 0 ] || fail "a dry run failed: $out"
kept debug/build/serde/aaaa111122223333
kept llvm-cov-target
echo "$out" | grep -q "would delete .*debug/build/serde/aaaa111122223333" || fail "the dry run does not list the old unit: $out"
echo "$out" | grep -q "would free .* in 5 paths" || fail "the dry run's summary: $out"

# The default is one day: a unit last used three days ago goes, one used today stays. Three, not
# two: a read counts within the days plus relatime's day (clean-target.sh), so a read two days ago
# is on that edge, and `touch -t` drops the seconds, so in a minute's first second the file was
# read exactly 48 hours ago, which GNU find counts as within `-atime -2` (it failed the gate so).
build
touch -a -m -t "$(date -u -d '3 days ago' +%Y%m%d%H%M 2>/dev/null || date -u -v-3d +%Y%m%d%H%M)" \
  "$t/release/build/serde/dddd000011112222/fingerprint/lib-x" "$t/release/build/serde/dddd000011112222/out/libx.rlib"
run
[ "$status" -eq 0 ] || fail "a default run failed: $out"
gone release/build/serde/dddd000011112222
kept debug/build/serde/bbbb444455556666
echo "$out" | grep -q "unused for 1 days" || fail "the default is not one day: $out"

# Under relatime a read moves the access time only once it is a day old: a unit read 30 hours
# ago (its access time not moved by later reads) still counts as used by the default day.
build
old "$t/release/build/serde/dddd000011112222/out/libx.rlib"
touch -a -t "$(date -d '30 hours ago' +%Y%m%d%H%M 2>/dev/null || date -v-30H +%Y%m%d%H%M)" \
  "$t/release/build/serde/dddd000011112222/fingerprint/lib-x"
touch -m -t "$OLD" "$t/release/build/serde/dddd000011112222/fingerprint/lib-x"
run
[ "$status" -eq 0 ] || fail "a default run failed: $out"
kept release/build/serde/dddd000011112222/out/libx.rlib

# --all: everything but tools/ and e2e-locales/, used or not; a dry run of it deletes nothing.
build
run --all --dry-run
kept debug/build/serde/bbbb444455556666
build
run --all
[ "$status" -eq 0 ] || fail "--all failed: $out"
gone debug
gone release
gone new.profraw
[ ! -e "$repo/default_old.profraw" ] || fail "--all kept the root's profraw"
kept tools/bin/tauri-driver
kept e2e-locales/de
echo "$out" | grep -q "all of target/ but tools/ and e2e-locales/" || fail "--all's summary: $out"

# Refused, deleting nothing: bad arguments, and a running cargo.
build
for args in "--days 0" "--days x" "--days" "--bogus"; do
  # shellcheck disable=SC2086 # each case is several words on purpose
  run $args
  [ "$status" -ne 0 ] || fail "'$args' was not refused"
  kept debug/build/serde/aaaa111122223333
done
FAKE_CARGO=1 run
[ "$status" -ne 0 ] || fail "ran while cargo runs"
echo "$out" | grep -q "cargo or rustc is running" || fail "a running cargo not named: $out"
kept debug/build/serde/aaaa111122223333

echo "clean-target.test: ok"
