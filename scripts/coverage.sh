#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The Rust tests under coverage, side by side (`make coverage`; decision
# 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone): the workspace's test
# programs are built once, instrumented (`cargo llvm-cov show-env`), in one `cargo test --no-run`
# (so with the workspace's features, as `cargo llvm-cov --workspace` builds them), then run
# COVERAGE_JOBS at a time (default: scripts/check-jobs.sh, as many as the gate's first pass), each in its package's folder as cargo runs it (its own runner, its own
# containers, its tests in parallel inside it), and one report merges them against the line floor.
# The same programs run as under `cargo llvm-cov --workspace`: every package's library, binaries
# and test targets (doc tests excluded, as cargo-llvm-cov excludes them); a program missing from
# the build fails the run.
#
#   sh scripts/coverage.sh <floor> [package to leave out]...
#   sh scripts/coverage.sh --jobs [package to leave out]...   prints the programs, one per line
set -eu

# The test programs cargo knows, as `<package> <kind> <name>` lines (kind: lib, bin or test).
programs() {
  cargo metadata --no-deps --format-version 1 --locked | node -e '
    const out = new Set(process.argv.slice(1));
    let text = "";
    process.stdin.on("data", (d) => (text += d)).on("end", () => {
      for (const pkg of JSON.parse(text).packages) {
        if (out.has(pkg.name)) continue;
        for (const t of pkg.targets) {
          if (t.test === false) continue;
          const kind = t.kind.includes("test") ? "test" : t.kind.includes("bin") ? "bin" : t.kind.some((k) => k.endsWith("lib")) ? "lib" : null;
          if (kind !== null) console.log(`${pkg.name} ${kind} ${t.name}`);
        }
      }
    });' "$@" | sort -u
}

if [ "${1:-}" = "--jobs" ]; then
  shift
  programs "$@"
  exit 0
fi

floor=${1:?usage: sh scripts/coverage.sh <floor> [package to leave out]...}
shift
excludes=""
for p in "$@"; do excludes="$excludes --exclude $p"; done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
programs "$@" >"$work/expected"
[ -s "$work/expected" ] || { echo "coverage: no test programs found" >&2; exit 1; }

# Its own target folder, target/coverage (task app-sync/19; decision
# 2026-12-22-the-coverage-run-builds-into-its-own-target-folder): in target/ it shared its test
# programs with every other cargo run in the tree. Its `clean` deleted the programs a `cargo test`
# beside it was running, and a build beside it (another change's tests: the file-lock waits) could
# rebuild, at the same paths, the programs this run was running, from other sources and without
# instrumentation: a program missing or not the one built here fails the run ("a test program
# failed", Error 123). And cargo does not count the coverage wrapper in its fingerprint, so a
# `cargo test` after this run ran the instrumented programs it left in target/debug.
CARGO_TARGET_DIR="$(pwd)/target/coverage"
export CARGO_TARGET_DIR
eval "$(cargo llvm-cov show-env --sh)"
cargo llvm-cov clean --workspace
# shellcheck disable=SC2086 # the excludes are words
cargo test --workspace $excludes --locked --no-run --message-format=json-render-diagnostics >"$work/build.json"
# Each built test program: `<package dir>\t<executable>\t<package> <kind> <name>`, the package named
# by its manifest as cargo metadata names it.
cargo metadata --no-deps --format-version 1 --locked >"$work/metadata.json"
node -e '
  const fs = require("fs");
  const path = require("path");
  const names = new Map(JSON.parse(fs.readFileSync(process.argv[1], "utf8")).packages.map((p) => [p.manifest_path, p.name]));
  for (const line of fs.readFileSync(process.argv[2], "utf8").split("\n")) {
    if (!line.startsWith("{")) continue;
    const m = JSON.parse(line);
    if (m.reason !== "compiler-artifact" || !m.profile.test || m.executable === null) continue;
    const kind = m.target.kind.includes("test") ? "test" : m.target.kind.includes("bin") ? "bin" : "lib";
    console.log(`${path.dirname(m.manifest_path)}\t${m.executable}\t${names.get(m.manifest_path)} ${kind} ${m.target.name}`);
  }' "$work/metadata.json" "$work/build.json" | sort -t "$(printf '\t')" -k3 >"$work/built"
cut -f3 "$work/built" | sort -u >"$work/built-names"
if ! cmp -s "$work/expected" "$work/built-names"; then
  echo "coverage: the build and the package list disagree on the test programs:" >&2
  diff "$work/expected" "$work/built-names" >&2 || true
  exit 1
fi
# A failing program's whole output is also kept in target/coverage-failures.log: a caller that keeps
# only the log's tail (`discipline tasks built`) lost which program failed (twice on 2026-12-22).
COVERAGE_FAILURES="$(pwd)/target/coverage-failures.log"
export COVERAGE_FAILURES
rm -f "$COVERAGE_FAILURES"
# Each program's output is printed whole when it ends, so the log reads program by program; any
# failure fails the target once every program has ended.
# shellcheck disable=SC2016 # expanded by the inner shell
# One item per line, passed NUL-separated: BSD xargs (macOS) has no `-d`.
tr '\t\n' '\034\000' <"$work/built" | xargs -0 -P "${COVERAGE_JOBS:-$(sh "$(dirname "$0")/check-jobs.sh")}" -n 1 sh -c '
  IFS=$(printf "\034"); set -f; set -- $1
  out=$(cd "$1" && "$2" 2>&1); status=$?
  printf "=== %s\n%s\n" "$3" "$out"
  if [ $status -ne 0 ]; then
    echo "coverage: $3 failed (exit $status); its output is kept in $COVERAGE_FAILURES"
    printf "=== %s (exit %s)\n%s\n" "$3" "$status" "$out" >>"$COVERAGE_FAILURES"
  fi
  exit $status' sh
cargo llvm-cov report --fail-under-lines "$floor"
