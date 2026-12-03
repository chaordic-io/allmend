#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The licence check (`make licence-check`, part of `make check`; docs/proposals/publishing-pass.md
# §3.1). Fails when:
#   - a source file (.rs .ts .tsx .js .mjs .cjs .css .sh, tracked or new and not ignored) has no
#     `SPDX-License-Identifier: AGPL-3.0-or-later` in its first three lines (SQL migrations are left
#     out on purpose: sqlx checks an applied migration's checksum);
#   - LICENSE is not the GNU AGPL-3.0 text, byte for byte (https://www.gnu.org/licenses/agpl-3.0.txt);
#   - a crate, app/package.json, its lockfile, the vault-wasm JS package or tauri.conf.json's
#     `bundle.license` (the installers' licence metadata) is not AGPL-3.0-or-later, or
#     `bundle.licenseFile` is not the repository's LICENSE;
#   - the copyright holder differs between NOTICE, Cargo.toml's `authors`, app/package.json's
#     `author` and tauri.conf.json's `bundle.copyright`;
#   - the version differs between the crates, app/package.json, its lockfile and tauri.conf.json.
# Usage: scripts/licence-check.sh [--fix] [repository root, default: the current one]
# `--fix` adds the SPDX line to the source files that lack it, then checks.
set -eu
# No pathname expansion: the unquoted path lists below must not match a name like `[id].tsx`
# against its siblings (the script uses no globs of its own).
set -f
# File names are split at newlines only (a path may hold spaces).
IFS='
'
fix=no
if [ "${1:-}" = "--fix" ]; then fix=yes; shift; fi
cd "${1:-.}"
SPDX="SPDX-License-Identifier: AGPL-3.0-or-later"
LICENCE_SHA256=0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0
problems=""
problem() { problems="$problems
$1"; }

json() { # json <file> <expression on `j`>: prints the value, empty when missing
  node -e 'const j = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8")); const v = eval(process.argv[2]); process.stdout.write(v == null ? "" : String(v));' "$1" "$2"
}

# --- Source headers -----------------------------------------------------------------------------
sources=$(git ls-files -co --exclude-standard -- '*.rs' '*.ts' '*.tsx' '*.js' '*.mjs' '*.cjs' '*.css' '*.sh')
missing=""
for f in $sources; do
  [ -f "$f" ] || continue
  if ! head -n 3 "$f" | grep -qF "$SPDX"; then
    if [ "$fix" = yes ]; then
      case "$f" in
        *.css) line="/* $SPDX */" ;;
        *.sh) line="# $SPDX" ;;
        *) line="// $SPDX" ;;
      esac
      tmp="$f.licence-check.tmp"
      if head -n 1 "$f" | grep -q '^#!'; then
        { head -n 1 "$f"; printf '%s\n' "$line"; tail -n +2 "$f"; } > "$tmp"
      else
        { printf '%s\n' "$line"; cat "$f"; } > "$tmp"
      fi
      cat "$tmp" > "$f" && rm -f "$tmp"
    else
      missing="$missing
  $f"
    fi
  fi
done
[ -z "$missing" ] || problem "source files without \"$SPDX\" in their first three lines (scripts/licence-check.sh --fix adds it):$missing"

# --- LICENSE ------------------------------------------------------------------------------------
if [ ! -f LICENSE ]; then
  problem "LICENSE is missing"
elif [ "$(sha256sum LICENSE | cut -d' ' -f1)" != "$LICENCE_SHA256" ]; then
  problem "LICENSE is not the GNU AGPL-3.0 text (https://www.gnu.org/licenses/agpl-3.0.txt, byte for byte)"
fi

# --- Licence metadata ---------------------------------------------------------------------------
ws_licence=$(sed -n 's/^license = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
[ "$ws_licence" = "AGPL-3.0-or-later" ] || problem "Cargo.toml [workspace.package] license is \"$ws_licence\", not AGPL-3.0-or-later"
crates=$(git ls-files -co --exclude-standard -- '*Cargo.toml' | grep -v '^Cargo.toml$' || true)
for c in $crates; do
  grep -q '^license.workspace = true$' "$c" || grep -q '^license = "AGPL-3.0-or-later"$' "$c" \
    || problem "$c: license is neither license.workspace = true nor \"AGPL-3.0-or-later\""
done
for p in app/package.json crates/vault-wasm/js/package.json; do
  [ "$(json "$p" 'j.license')" = "AGPL-3.0-or-later" ] || problem "$p: license is not AGPL-3.0-or-later"
done
[ "$(json app/package-lock.json 'j.packages[""].license')" = "AGPL-3.0-or-later" ] \
  || problem "app/package-lock.json: the root package's license is not AGPL-3.0-or-later (npm install updates it)"
[ "$(json app/src-tauri/tauri.conf.json 'j.bundle.license')" = "AGPL-3.0-or-later" ] \
  || problem "app/src-tauri/tauri.conf.json: bundle.license is not AGPL-3.0-or-later"
[ "$(json app/src-tauri/tauri.conf.json 'j.bundle.licenseFile')" = "../../LICENSE" ] \
  || problem "app/src-tauri/tauri.conf.json: bundle.licenseFile is not \"../../LICENSE\""

# --- The copyright holder -----------------------------------------------------------------------
notice_line=$(grep -m 1 '^Copyright (C) ' NOTICE 2>/dev/null || true)
holder=$(printf '%s' "$notice_line" | sed -n 's/^Copyright (C) [0-9][0-9-]* \(.*\)$/\1/p')
if [ -z "$holder" ]; then
  problem "NOTICE has no \"Copyright (C) <year> <holder>\" line"
else
  [ "$(sed -n 's/^authors = \["\(.*\)"\]$/\1/p' Cargo.toml | head -n 1)" = "$holder" ] \
    || problem "Cargo.toml [workspace.package] authors is not [\"$holder\"] (NOTICE)"
  [ "$(json app/package.json 'j.author')" = "$holder" ] || problem "app/package.json: author is not \"$holder\" (NOTICE)"
  [ "$(json app/src-tauri/tauri.conf.json 'j.bundle.copyright')" = "$notice_line" ] \
    || problem "app/src-tauri/tauri.conf.json: bundle.copyright is not \"$notice_line\" (NOTICE)"
fi

# --- One version --------------------------------------------------------------------------------
version=$(json app/src-tauri/tauri.conf.json 'j.version')
[ -n "$version" ] || problem "app/src-tauri/tauri.conf.json has no version"
# The fuzz targets' own crate (never built for a release) keeps 0.0.0.
for c in $(printf '%s\n' "$crates" | grep -v '^crates/vault-core/fuzz/Cargo.toml$'); do
  v=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$c" | head -n 1)
  [ "$v" = "$version" ] || problem "$c: version $v, not $version (tauri.conf.json)"
done
[ "$(json app/package.json 'j.version')" = "$version" ] || problem "app/package.json: version is not $version (tauri.conf.json)"
[ "$(json app/package-lock.json 'j.packages[""].version')" = "$version" ] \
  || problem "app/package-lock.json: the root package's version is not $version (tauri.conf.json)"

if [ -n "$problems" ]; then
  echo "licence-check:$problems" >&2
  exit 1
fi
echo "licence-check: ok"
