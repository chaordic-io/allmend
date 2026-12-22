#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# scripts/coverage.sh's list of runs: every test program of every package left in, so the side by
# side coverage run tests what `cargo llvm-cov --workspace` did (decision
# 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone).
set -eu
here=$(dirname "$0")
fail() { echo "coverage.test: $1" >&2; exit 1; }
runs=$(sh "$here/coverage.sh" --jobs vault-app)
for want in "vault-core lib vault_core" "allmend-server test db" "vault-cli bin allmend" "vault-store test store"; do
  printf '%s\n' "$runs" | grep -qx -- "$want" || fail "missing: $want"
done
printf '%s\n' "$runs" | grep -q "vault-app" && fail "vault-app is left out, it has its own run"
# One run per test target cargo knows: the library, binaries and test targets of every package.
expected=$(cargo metadata --no-deps --format-version 1 --locked | node -e '
  let t = ""; process.stdin.on("data", (d) => (t += d)).on("end", () => {
    let n = 0;
    for (const p of JSON.parse(t).packages) if (p.name !== "vault-app") for (const x of p.targets) if (x.test !== false && (x.kind.includes("test") || x.kind.includes("bin") || x.kind.some((k) => k.endsWith("lib")))) n += 1;
    console.log(n);
  });')
[ "$(printf '%s\n' "$runs" | grep -c .)" -eq "$expected" ] || fail "expected $expected runs, got: $runs"
# The Makefile's coverage target runs it, with the floor.
grep -q '^	sh scripts/coverage.sh $(COVERAGE_MIN) vault-app$' "$here/../Makefile" || fail "make coverage does not run scripts/coverage.sh"
# A failing program's output is kept whole in a file, for callers that keep only the log's tail.
grep -q '>>"$COVERAGE_FAILURES"' "$here/coverage.sh" || fail "a failing program's output is not kept"
grep -q '^COVERAGE_FAILURES="$(pwd)/target/coverage-failures.log"$' "$here/coverage.sh" || fail "the failures file is not in target/"
# Its own target folder: in target/ it shared its test programs with every other cargo run, whose
# builds and its own `clean` replaced or deleted them mid-run (task app-sync/19).
grep -q '^CARGO_TARGET_DIR="$(pwd)/target/coverage"$' "$here/coverage.sh" || fail "the run does not build into target/coverage"
grep -q '^export CARGO_TARGET_DIR$' "$here/coverage.sh" || fail "the run's target folder is not exported"
[ "$(grep -n '^export CARGO_TARGET_DIR$' "$here/coverage.sh" | cut -d: -f1)" -lt "$(grep -n '^eval "$(cargo llvm-cov show-env' "$here/coverage.sh" | cut -d: -f1)" ] ||
  fail "the target folder is set after cargo llvm-cov show-env, which reads it"
echo "coverage.test: ok"
