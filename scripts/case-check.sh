#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Paths that only a case-sensitive file system tells apart (`make case-check`, part of `make check`):
# macOS and Windows file systems ignore letter case, so two tracked paths that differ only in case
# check out as one file, two folders that differ only in case (`src/Shell/a.ts`, `src/shell/b.ts`)
# check out as one folder, and two modules in one folder whose names differ only in case and
# extension (`menu.ts` and `Menu.tsx`) make an import of either (`./Menu`) find the other. The
# Linux gate never saw it; the macOS and Windows desktop builds failed on it (2026-12-04).
# Usage: case-check.sh [repo]. Reads the tracked and the untracked, not ignored, files.
set -eu
cd "${1:-.}"
found=$(git ls-files --cached --others --exclude-standard | awk '
  {
    lower = tolower($0)
    if (lower in path && path[lower] != $0) print "same path but for case: " path[lower] " and " $0
    path[lower] = $0
    # Every folder on the way: two spellings of one folder check out as one.
    n = split($0, part, "/")
    prefix = ""
    for (i = 1; i < n; i++) {
      prefix = (i == 1) ? part[i] : prefix "/" part[i]
      dkey = tolower(prefix)
      if (dkey in dir && dir[dkey] != prefix && !((dkey SUBSEP prefix) in told)) {
        print "same folder but for case: " dir[dkey] " and " prefix
        told[dkey SUBSEP prefix] = 1
      }
      if (!(dkey in dir)) dir[dkey] = prefix
    }
    # A module: the folder and the name without its script extension (a test keeps ".test").
    if ($0 ~ /\.(d\.ts|ts|tsx|js|jsx|mjs|cjs)$/) {
      stem = $0
      sub(/\.(d\.ts|ts|tsx|js|jsx|mjs|cjs)$/, "", stem)
      key = tolower(stem)
      if (key in module && module[key] != stem) print "modules an import cannot tell apart on macOS or Windows: " module_file[key] " and " $0
      module[key] = stem
      module_file[key] = $0
    }
  }')
if [ -n "$found" ]; then
  echo "$found" >&2
  echo "case-check: rename one of each pair so the names differ in more than letter case" >&2
  exit 1
fi
echo "case-check: ok"
