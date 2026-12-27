#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Frees the space in target/ that no build uses any more (`make clean-stale`): everything in
# target/ can be built again, so the worst a deletion costs is a rebuild, never a file of ours.
#
#   scripts/clean-target.sh [--days N] [--all] [--dry-run]
#
# A build reads its units' fingerprints each time it runs, so a unit whose fingerprint nobody read
# (or wrote) in N days (default 1, owner 2026-12-26: what nothing works with now goes; run it
# after a full verified point, which reads everything a command of ours still uses) belongs to no
# build still made: an old version of a dependency,
# old features or flags, a profile or target folder no longer built. Deleted, each whole:
# - such a cargo unit, `target/**/build/<crate>/<hash>/` (cargo's build-dir layout, one folder per
#   unit with its fingerprint and outputs);
# - such a crate's incremental cache, `target/**/incremental/<crate>-<id>/`;
# - a folder directly in target/ with nothing in it read or written in N days (a target folder an
#   older Makefile used, such as llvm-cov-target), except tools/ and e2e-locales/, which the
#   Makefile makes once and keeps;
# - coverage leftovers older than a day: *.profraw directly in target/ and in the repository root.
# --all deletes everything in target/ but tools/ and e2e-locales/, used or not: the next build
# starts from nothing.
# The programs and bundles cargo puts at the top of a profile folder stay.
# Last access times need a file system that keeps them (Linux's default `relatime` does); without
# them a unit counts as used when it was last built, which only rebuilds more. Under `relatime` a
# read moves the access time only once it is a day old, so a file read an hour ago can show one
# up to a day older: a read counts as use within N days plus that day (a write within N days).
# Refused while cargo or rustc runs on this computer. Bash 3.2 (macOS) runs it. Tested by
# scripts/clean-target.test.sh.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
target="${CLEAN_TARGET_DIR:-$root/target}"
days=1
dry=0
all=0

die() { echo "clean-target: $*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --days) [ $# -ge 2 ] || die "--days needs a value"; days="$2"; shift ;;
    --days=*) days="${1#--days=}" ;;
    --dry-run) dry=1 ;;
    --all) all=1 ;;
    -h | --help) sed -n '3,28p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown argument '$1' (see --help)" ;;
  esac
  shift
done
case "$days" in
  '' | *[!0-9]*) die "--days must be a whole number of days, not '$days'" ;;
esac
[ "$days" -ge 1 ] || die "--days must be at least 1"
[ -d "$target" ] || { echo "clean-target: no $target, nothing to do"; exit 0; }

if pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1; then
  die "cargo or rustc is running: run this when no build or test runs"
fi

freed=0
count=0
# kib <path>: its size in KiB.
kib() { du -sk "$1" 2>/dev/null | cut -f1; }
# drop <path>: deletes it (or, in a dry run, lists it), counting its size.
drop() {
  size=$(kib "$1")
  freed=$((freed + ${size:-0}))
  count=$((count + 1))
  if [ "$dry" -eq 1 ]; then
    echo "would delete ${size}K $1"
  else
    rm -rf "$1"
  fi
}
# used <path>: a file in it was read within the last N days plus relatime's day, or written
# within the last N days. Files only: listing a folder (this script's own walk included) sets the
# folder's access time.
read_days=$((days + 1))
used() {
  [ -n "$(find "$1" -type f \( -atime "-$read_days" -o -mtime "-$days" \) -print 2>/dev/null | head -n 1)" ]
}

# --all: everything but the tools and the locales, files directly in target/ too.
if [ "$all" -eq 1 ]; then
  for path in "$target"/* "$target"/.[!.]* "$root"/*.profraw; do
    [ -e "$path" ] || continue
    case "$(basename "$path")" in tools | e2e-locales) continue ;; esac
    drop "$path"
  done
  mib=$((freed / 1024))
  if [ "$dry" -eq 1 ]; then
    echo "clean-target: would free ${mib} MiB in $count paths (all of target/ but tools/ and e2e-locales/)"
  else
    echo "clean-target: freed ${mib} MiB in $count paths (all of target/ but tools/ and e2e-locales/)"
  fi
  exit 0
fi

# Folders directly in target/ that no build touched (a profile or target folder inside one is
# handled below when the folder itself is still used).
# Their paths are kept so the walk below skips what is inside them (a dry run deletes nothing).
dropped=""
for dir in "$target"/*/; do
  dir="${dir%/}"
  case "$(basename "$dir")" in tools | e2e-locales) continue ;; esac
  used "$dir" || { drop "$dir"; dropped="$dropped$dir/
"; }
done
# inside_dropped <path>: the path is in a folder already deleted (or listed) above.
inside_dropped() {
  printf '%s' "$dropped" | {
    while read -r d; do
      case "$1" in "$d"*) exit 0 ;; esac
    done
    exit 1
  }
}

# Cargo units and incremental caches nothing read in N days, listed first so the walk never meets
# a folder it deleted.
list=$(mktemp)
trap 'rm -f "$list"' EXIT
find "$target" -type d -name fingerprint -path '*/build/*/*/fingerprint' 2>/dev/null | while read -r fp; do
  unit="$(dirname "$fp")"
  used "$fp" || echo "$unit"
done >"$list"
find "$target" -type d -name incremental 2>/dev/null | while read -r inc; do
  for cache in "$inc"/*/; do
    [ -d "$cache" ] || continue
    cache="${cache%/}"
    used "$cache" || echo "$cache"
  done
done >>"$list"
while read -r path; do
  inside_dropped "$path" || drop "$path"
done <"$list"

# Coverage leftovers.
for f in "$target"/*.profraw "$root"/*.profraw; do
  [ -f "$f" ] || continue
  [ -n "$(find "$f" -mtime -1 2>/dev/null)" ] || drop "$f"
done

mib=$((freed / 1024))
if [ "$dry" -eq 1 ]; then
  echo "clean-target: would free ${mib} MiB in $count paths (unused for $days days)"
else
  echo "clean-target: freed ${mib} MiB in $count paths (unused for $days days)"
fi
