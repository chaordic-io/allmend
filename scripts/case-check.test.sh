#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The case check's own test (`make case-check` runs it first): in a scratch repository, distinct
# names pass; two paths, two folders or two modules in one folder that differ only in letter case fail.
set -eu
check="$(cd "$(dirname "$0")" && pwd)/case-check.sh"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cd "$dir"
git init -q .
mkdir -p src/shell docs
echo x > src/shell/Menu.tsx
echo x > src/shell/appMenu.ts
echo x > src/shell/Menu.test.tsx
expect() { # expect pass|fail <what>
  if sh "$check" . >/dev/null 2>&1; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || { echo "case-check.test: expected $1, got $got: $2" >&2; exit 1; }
}
expect pass "distinct names"
echo x > src/shell/menu.ts
expect fail "menu.ts beside Menu.tsx"
rm src/shell/menu.ts
echo x > src/shell/menu.test.ts
expect fail "menu.test.ts beside Menu.test.tsx"
rm src/shell/menu.test.ts
# Staged in the index only, so the scenario holds on a file system that ignores case too.
blob=$(git hash-object -w --stdin </dev/null)
stage() { for p in "$@"; do git update-index --add --cacheinfo "100644,$blob,$p"; done; }
unstage() { git update-index --force-remove "$@"; }
stage docs/Notes.md docs/notes.md
expect fail "docs/notes.md and docs/Notes.md"
unstage docs/Notes.md docs/notes.md
expect pass "the pair gone"
stage src/Shell/a.ts src/shell/b.ts
expect fail "src/Shell/a.ts and src/shell/b.ts"
unstage src/Shell/a.ts
expect pass "one spelling of the folder"
unstage src/shell/b.ts
echo x > docs/menu.ts
expect pass "the same name in another folder"
echo "case-check.test: ok"
