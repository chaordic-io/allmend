#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The name check (`make name-check`, part of `make check`): fails when the product's earlier name
# appears, in any letter case, in a file's text or path outside the allow-list below, so the rename
# to Allmend stays complete (docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md,
# docs/proposals/rename-to-allmend.md "Name guard"). Looks at tracked files and at new files git
# doesn't ignore. Usage: scripts/name-check.sh [repository root, default: the current one]
set -eu
cd "${1:-.}"
OLD=mimirbase
# History keeps the names it was written with: decisions and their generated index, the build
# history, the review loop's records, the rename's own proposal; this script and its test name
# the old word to look for it. Generated proptest seeds record the shrunk values of their time.
set -- \
  ':(exclude)docs/decisions/' \
  ':(exclude)docs/DECISIONS.md' \
  ':(exclude)docs/history.md' \
  ':(exclude,glob)CHANGELOG*' \
  ':(exclude).agents/HISTORY.md' \
  ':(exclude).claude/review/ledger.jsonl' \
  ':(exclude).claude/review/history.jsonl' \
  ':(exclude).claude/review/trees.jsonl' \
  ':(exclude)docs/proposals/rename-to-allmend.md' \
  ':(exclude)crates/vault-wasm/proptest-regressions/' \
  ':(exclude)scripts/name-check.sh' \
  ':(exclude)scripts/name-check.test.sh'
found=$( { git grep -I -i -l --untracked -e "$OLD" -- . "$@" || true; \
           git ls-files -co --exclude-standard -- . "$@" | grep -i "$OLD" || true; } | sort -u)
if [ -n "$found" ]; then
  echo "name-check: the earlier product name is still in these files (rename it to Allmend, or, for history, see the allow-list in scripts/name-check.sh):" >&2
  echo "$found" >&2
  exit 1
fi
echo "name-check: ok"
