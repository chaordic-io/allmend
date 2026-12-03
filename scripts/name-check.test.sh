#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The name check's own test (`make name-check` runs it first): in a scratch repository, a clean
# tree passes; the earlier name in a living file's text (any case), in a new untracked file, or in
# a path fails; the same text in an allow-listed file passes.
set -eu
check="$(cd "$(dirname "$0")" && pwd)/name-check.sh"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cd "$dir"
git init -q .
mkdir -p docs/decisions crates/x
echo "Allmend" > README.md
git add README.md
expect() { # expect pass|fail <what>
  if sh "$check" . >/dev/null 2>&1; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || { echo "name-check.test: expected $1, got $got: $2" >&2; exit 1; }
}
expect pass "a clean tree"
echo "named Mimirbase on 2026-11-27" > docs/decisions/old.md
git add docs/decisions/old.md
expect pass "a decision keeps the old name"
echo "run MIMIRBASE_LOG=debug" > crates/x/main.rs
expect fail "an untracked file with the old name in upper case"
git add crates/x/main.rs
expect fail "a tracked file with the old name"
echo "run ALLMEND_LOG=debug" > crates/x/main.rs
expect pass "the file renamed"
echo "x" > crates/x/mimirbased.toml
expect fail "the old name in a path"
rm crates/x/mimirbased.toml
expect pass "the path gone"
echo "name-check.test: ok"
