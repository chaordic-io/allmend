#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# "Starts on a clean machine" for the macOS bundle (`make bundle-smoke` on a Mac, R-3.6.138;
# docs/proposals/starts-everywhere.md): the app and dmg `make bundles` left in BUNDLE_DIR (default
# target/release/bundle, or target/$BUNDLE_TARGET/release/bundle when BUNDLE_TARGET is set, as for
# the release build, aarch64-apple-darwin) are checked the way release.yml keeps them:
#   - the third-party notices and the LICENSE are in the app (R-3.6.145);
#   - the app and everything in it carries a valid ad-hoc signature (tauri.conf.json
#     `signingIdentity: "-"`; Developer ID and notarisation come later, proposal step 6);
#   - every program in Contents/MacOS is built for Apple silicon (arm64), the only Macs supported
#     (product owner 2026-12-11, R-3.6.137);
#   - the app copied out of the dmg, as people get it (no licence agreement to answer), starts with a fresh HOME (its config folder
#     is under it) on an empty folder: still running after the wait, and the folder a vault
#     (scripts/bundle-smoke.sh --vault), is a pass.
#
#   sh scripts/bundle-smoke-macos.sh
#   sh scripts/bundle-smoke-macos.sh --archs "<wanted>" "<present>"   (exit 0 when every wanted one is present)
# Tested by scripts/bundle-smoke-macos.test.sh.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"

# Exit 0 when every architecture in $1 is in $2; else name the missing ones.
archs() {
  missing=""
  for a in $1; do
    case " $2 " in *" $a "*) ;; *) missing="$missing $a" ;; esac
  done
  [ -z "$missing" ] || { echo "lacks$missing (has: $2)" >&2; return 1; }
}

case "${1:-}" in
  --archs) archs "$2" "$3"; exit $? ;;
  "") ;;
  *) echo "usage: sh scripts/bundle-smoke-macos.sh [--archs <wanted> <present>]" >&2; exit 2 ;;
esac

[ "$(uname -s)" = Darwin ] || { echo "bundle-smoke-macos: runs on macOS only" >&2; exit 2; }
target="${BUNDLE_TARGET:-}"
dir="${BUNDLE_DIR:-target/${target:+$target/}release/bundle}"
want=arm64

fail() { echo "bundle-smoke-macos: $*" >&2; exit 1; }
one() { # <glob>: the one file it matches, or fail
  set -- $1
  [ $# = 1 ] && [ -e "$1" ] || fail "expected one $(basename "$1"), found: $*  (run make bundles first)"
  echo "$1"
}

app=$(one "$dir/macos/*.app")
dmg=$(one "$dir/dmg/*.dmg")
echo "app: $app"
echo "dmg: $dmg"

echo "== third-party notices and LICENSE"
test -s "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt" || fail "no THIRD-PARTY-NOTICES.txt in the app"
# The AGPL text travels in the app (the dmg asks no agreement; tauri.macos.conf.json).
grep -q "GNU AFFERO GENERAL PUBLIC LICENSE" "$app/Contents/Resources/LICENSE" || fail "no LICENSE in the app"

echo "== signature (ad-hoc)"
codesign --verify --deep --strict --verbose=2 "$app"
codesign --display --verbose=2 "$app" 2>&1 | grep -q "Signature=adhoc" || fail "the app is not signed ad-hoc"

echo "== architectures (want: $want)"
for program in "$app"/Contents/MacOS/*; do
  have=$(lipo -archs "$program")
  echo "$(basename "$program"): $have"
  archs "$want" "$have" || fail "$(basename "$program") lacks an architecture"
done

echo "== starts from the dmg on an empty folder"
# Under target/, not the system's temporary folder: WebKit can't issue its sandbox extension for an
# app inside /var/folders/…/T and says so in the log ("sandbox_extension_issue_file_to_process
# failed … Operation not permitted", 2026-12-11), which an app people install never shows.
mkdir -p target
work=$(cd "$(mktemp -d target/bundle-smoke-macos.XXXXXX)" && pwd)
mnt="$work/mnt"
mkdir "$mnt" "$work/apps" "$work/home" "$work/vault"
pid=""
cleanup() {
  [ -n "$pid" ] && kill "$pid" 2>/dev/null || true
  hdiutil detach -quiet "$mnt" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT
# The dmg opens without a licence agreement (product owner 2026-12-11: "no license prompt
# necessary"; tauri.macos.conf.json): one would wait for an answer, and with none on stdin hdiutil
# cancels ("attach canceled") and the smoke fails.
hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$dmg" </dev/null >/dev/null
cp -R "$mnt"/*.app "$work/apps"/
hdiutil detach -quiet "$mnt"
copy=$(one "$work/apps/*.app")
program="$copy/Contents/MacOS/$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$copy/Contents/Info.plist")"
HOME="$work/home" "$program" "$work/vault" >"$work/app.log" 2>&1 &
pid=$!
started=no
for _ in $(seq 1 60); do
  if sh "$here/bundle-smoke.sh" --vault "$work/vault" 2>/dev/null; then started=yes; break; fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 1
done
sleep 5
running=no
kill -0 "$pid" 2>/dev/null && running=yes
# Stop it and wait, so the shell does not report the stopped job.
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true
pid=""
echo "folder: $(ls -A "$work/vault" | tr '\n' ' ')"
cat "$work/app.log"
[ "$started" = yes ] && [ "$running" = yes ] || fail "the app did not start on an empty folder (vault: $started, running: $running)"
echo "bundle-smoke-macos: pass"
