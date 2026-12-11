#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Makes folder $1 hold links to the macOS system tools the Tauri bundler calls by name and needs
# Apple's own of, and prints the folder, to be put first on the bundler's PATH (`make bundles` on a
# Mac). Today that is `xattr`: the bundler runs `xattr -cr` on the app, and the `xattr` a Python
# environment's `xattr` package installs has no -r (2026-12-11). Tested by
# scripts/bundle-smoke-macos.test.sh.
set -eu
dir="$1"
mkdir -p "$dir"
for tool in xattr; do
  [ -x "/usr/bin/$tool" ] || { echo "apple-tools: no /usr/bin/$tool" >&2; exit 1; }
  ln -sf "/usr/bin/$tool" "$dir/$tool"
done
echo "$dir"
