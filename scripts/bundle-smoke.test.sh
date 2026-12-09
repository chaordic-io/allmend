#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The bundle smoke's own test (`make bundle-smoke-test`, part of `make check`; the smoke itself
# needs Docker and the bundles, and runs as `make bundle-smoke`): the verdict on a run by the
# build's and the image's glibc, the vault check, the image list (every image pinned by digest,
# the deb, rpm and AppImage each on the images the proposal names), and the release build's
# base, which makes every image expected.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
smoke="$here/bundle-smoke.sh"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
fail() { echo "bundle-smoke.test: $*" >&2; exit 1; }

# verdict <build> <image> <outcome> <expected label> <expected status>
verdict() {
  status=0
  label=$(sh "$smoke" --verdict "$1" "$2" "$3") || status=$?
  [ "$label" = "$4" ] || fail "verdict $1 $2 $3: '$label', expected '$4'"
  [ "$status" = "$5" ] || fail "verdict $1 $2 $3: exit $status, expected $5"
}
verdict 2.35 2.35 pass "pass" 0
verdict 2.35 2.39 pass "pass" 0
verdict 2.35 2.39 fail "FAIL" 1
verdict 2.36 2.42 fail "FAIL" 1
# Minor versions compare as numbers, not as text: 2.9 is older than 2.10.
verdict 2.10 2.9 fail "not expected: built on glibc 2.10, image has 2.9" 0
verdict 2.9 2.10 fail "FAIL" 1
verdict 2.36 2.35 fail "not expected: built on glibc 2.36, image has 2.35" 0
verdict 2.36 2.35 pass "pass (not expected: built on glibc 2.36, image has 2.35)" 0
verdict 3.0 2.99 fail "not expected: built on glibc 3.0, image has 2.99" 0
# A run that broke before it said its glibc counts: a failure is never excused by not knowing.
verdict 2.36 unknown fail "FAIL" 1
verdict 2.36 "" fail "FAIL" 1

# The vault check: every file `allmend init` writes, or it fails naming what is missing.
mkdir -p "$dir/v/.allmend" "$dir/v/views"
touch "$dir/v/AGENTS.md"
if out=$(sh "$smoke" --vault "$dir/v" 2>&1); then fail "--vault passed without Inbox.md"; fi
echo "$out" | grep -q "missing Inbox.md" || fail "--vault does not name Inbox.md: $out"
touch "$dir/v/Inbox.md"
sh "$smoke" --vault "$dir/v" || fail "--vault failed on a vault"
if sh "$smoke" --vault "$dir/empty" 2>/dev/null; then fail "--vault passed on no folder"; fi

# The images: each pinned by digest; the deb on both Ubuntus and Debian, the rpm on Fedora, the
# AppImage on all five (proposal §3.4; §Q3 (a): Ubuntu 22.04 and Debian 12 the oldest supported).
targets=$(sh "$smoke" --targets)
[ "$(echo "$targets" | wc -l | tr -d ' ')" = 5 ] || fail "expected 5 images: $targets"
echo "$targets" | while read -r name image pm kinds; do
  echo "$image" | grep -Eq '^docker\.io/library/[a-z]+:[0-9a-z.]+@sha256:[0-9a-f]{64}$' || fail "$name is not pinned by digest: $image"
  case $kinds in *appimage*) ;; *) fail "$name runs no AppImage" ;; esac
  case $pm in apt | dnf | pacman) ;; *) fail "$name: unknown package manager $pm" ;; esac
done
for want in "ubuntu-22.04 apt deb,appimage" "ubuntu-24.04 apt deb,appimage" "debian-12 apt deb,appimage" "fedora-45 dnf rpm,appimage" "arch pacman appimage"; do
  set -- $want
  echo "$targets" | grep -q "^$1 [^ ]* $2 $3\$" || fail "no '$want' in the images"
done

# apt: a failed install (a mirror mid-update, 404) gets fresh lists and one more try; a second
# failure fails. A fake apt-get records its calls and fails the first install.
mkdir -p "$dir/bin"
cat >"$dir/bin/apt-get" <<'FAKE'
#!/bin/sh
echo "$*" >>"$APT_CALLS"
case $1 in install) [ -e "$APT_CALLS.ok" ] || { touch "$APT_CALLS.ok"; [ -z "${APT_ALWAYS_FAIL:-}" ] || rm -f "$APT_CALLS.ok"; exit 100; } ;; esac
exit 0
FAKE
chmod +x "$dir/bin/apt-get"
export APT_CALLS="$dir/calls" APT_RETRY_WAIT=0
PATH="$dir/bin:$PATH" sh "$smoke" --apt-install --no-install-recommends xvfb || fail "--apt-install did not try again"
calls=$(tr '\n' '|' <"$dir/calls")
[ "$calls" = "install -y --no-install-recommends xvfb|update|install -y --no-install-recommends xvfb|" ] || fail "apt calls: $calls"
rm -f "$dir/calls" "$dir/calls.ok"
if APT_ALWAYS_FAIL=1 PATH="$dir/bin:$PATH" sh "$smoke" --apt-install xvfb >/dev/null 2>&1; then fail "--apt-install passed after two failures"; fi
[ "$(grep -c '^install' "$dir/calls")" = 2 ] || fail "not exactly two installs: $(cat "$dir/calls")"

# Arch installs from the Arch Linux Archive of one day, the whole system synced to it first, never
# from today's mirrors onto the pinned base (a partial upgrade, `pacman -Sy`).
grep -Eq '^ARCH_ARCHIVE="https://archive\.archlinux\.org/repos/[0-9]{4}/[0-9]{2}/[0-9]{2}"$' "$smoke" || fail "Arch is not pinned to a day of the archive"
grep -q 'echo "Server = $ARCH_ARCHIVE/\\$repo/os/\\$arch" >/etc/pacman.d/mirrorlist' "$smoke" || fail "pacman's mirror is not the archive"
grep -q 'pacman -Syyuu --noconfirm ' "$smoke" || fail "Arch is not synced to the archive's day"
if grep -Eq 'pacman -Sy[^yu]|pacman -Sy$' "$smoke"; then fail "pacman -Sy (a partial upgrade) is still used"; fi

# Releases are built on the oldest supported Ubuntu, whose glibc is the oldest image's, so every
# image is expected for a release build; and the release job runs this smoke on what it built.
release="$here/../.github/workflows/release.yml"
grep -q "os: ubuntu-22.04" "$release" || fail "release.yml does not build Linux on ubuntu-22.04"
grep -q "make bundle-smoke" "$release" || fail "release.yml does not run the bundle smoke"
echo "bundle-smoke.test: ok"
