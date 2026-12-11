#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The macOS bundle smoke's own test (`make bundle-smoke-test`, part of `make check`, on every OS;
# the smoke itself needs a Mac and the bundles): the check that each program carries the wanted
# architectures, and Apple's xattr first on the bundler's PATH.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
smoke="$here/bundle-smoke-macos.sh"
fail() { echo "bundle-smoke-macos.test: $*" >&2; exit 1; }

# archs <wanted> <present> <expected status>
archs() {
  status=0
  sh "$smoke" --archs "$1" "$2" 2>/dev/null || status=$?
  [ "$status" = "$3" ] || fail "--archs '$1' '$2': exit $status, expected $3"
}
archs "arm64 x86_64" "x86_64 arm64" 0
archs "arm64" "x86_64 arm64" 0
archs "arm64 x86_64" "arm64" 1
archs "x86_64" "arm64" 1
# A name that only contains a wanted one is not it.
archs "arm64" "arm64e" 1
out=$(sh "$smoke" --archs "arm64 x86_64" "arm64" 2>&1 || true)
echo "$out" | grep -q "lacks x86_64" || fail "--archs does not name the missing architecture: $out"

# Apple's xattr first on the bundler's PATH (scripts/apple-tools.sh, `make bundles` on a Mac): with
# an `xattr` that has no -r earlier on PATH, as a Python environment's `xattr` package installs
# (2026-12-11: "failed to run xattr: option -r not recognized"), `xattr -cr` on an app still works.
if [ "$(uname -s)" = Darwin ]; then
  dir=$(mktemp -d)
  trap 'rm -rf "$dir"' EXIT
  mkdir "$dir/python-bin" "$dir/Some.app"
  printf '#!/bin/sh\ncase " $* " in *" -cr "*|*" -r "*) echo "option -r not recognized" >&2; exit 64 ;; esac\n' >"$dir/python-bin/xattr"
  chmod +x "$dir/python-bin/xattr"
  if PATH="$dir/python-bin:$PATH" xattr -cr "$dir/Some.app" 2>/dev/null; then fail "the fake xattr took -r"; fi
  tools=$(sh "$here/apple-tools.sh" "$dir/apple") || fail "apple-tools.sh failed"
  [ "$tools" = "$dir/apple" ] || fail "apple-tools.sh printed '$tools', expected $dir/apple"
  PATH="$tools:$dir/python-bin:$PATH" xattr -cr "$dir/Some.app" || fail "xattr -cr failed with apple-tools first on PATH"
  # Running it again (every `make bundles`) keeps the links.
  sh "$here/apple-tools.sh" "$dir/apple" >/dev/null || fail "apple-tools.sh failed on a second run"
  [ "$(readlink "$dir/apple/xattr")" = /usr/bin/xattr ] || fail "apple/xattr is not Apple's"
fi

echo "bundle-smoke-macos.test: ok"
