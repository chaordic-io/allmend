#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# "Starts on a clean machine" for the Linux bundles (`make bundle-smoke`, R-3.6.138;
# docs/proposals/starts-everywhere.md §3.4): each bundle in BUNDLE_DIR (default
# target/release/bundle, what `make bundles` leaves) is installed on a clean distribution image the
# way the help page tells people to, and must start on an empty folder and make it a vault:
#   - the deb with `apt-get install ./….deb` on Ubuntu 22.04, Ubuntu 24.04 and Debian 12;
#   - the rpm with `dnf install ./….rpm` on Fedora;
#   - the AppImage (APPIMAGE_EXTRACT_AND_RUN=1, no FUSE in a container) on each of those and Arch.
# Each run is a fresh container (`docker create` + `docker cp`: a bind mount from a container
# doesn't reach a rootless Podman host); the app runs as a normal user under xvfb-run with a fresh
# XDG_CONFIG_HOME on an empty folder, `timeout 20`: exit 124 (still running) and `.allmend`,
# `AGENTS.md`, `Inbox.md` and `views` in the folder is a pass.
#
# A build runs only on systems at least as new as the one it was built on: glibc, and for the
# AppImage also the libraries it takes from the system (an AppImage built on Debian 12 fails on
# Ubuntu 22.04 over HarfBuzz, not glibc). The system's age is told by its glibc, so a run on an
# image with an older glibc than the build machine's is "not expected": it runs, its output and
# verdict are shown, and it does not fail the smoke. Release builds are made on Ubuntu 22.04 (release.yml), the oldest
# supported system, so every image is expected there. BUILD_GLIBC overrides the build machine's
# version (default: this machine's, where `make bundles` builds). Any expected run that fails, or
# a missing bundle, fails the smoke.
#
#   sh scripts/bundle-smoke.sh                  every image and bundle
#   BUNDLE_SMOKE_ONLY="arch debian-12" sh …     only these images
#   sh scripts/bundle-smoke.sh --targets        the images, one per line: name image family kinds
#   sh scripts/bundle-smoke.sh --verdict <build glibc> <image glibc> <pass|fail>
#   sh scripts/bundle-smoke.sh --vault <folder> (exit 0 when the folder became a vault)
# (`--inside` is the part that runs in a container.) Tested by scripts/bundle-smoke.test.sh.
set -eu

DOCKER=${DOCKER:-docker}

# The images, pinned by digest (E6); the tag says what each is. Ubuntu 22.04 and Debian 12 are the
# oldest supported (proposal §Q3 (a)); Fedora is its latest stable release on 2026-12-03; Arch is
# rolling, so its digest is the base of that day, and its packages come from the Arch Linux
# Archive's repositories of the day before (ARCH_ARCHIVE; complete when the image was taken),
# never from today's mirrors: a partial upgrade onto the frozen base, which Arch doesn't support,
# would break the run as the image ages, through no fault of the AppImage.
ARCH_ARCHIVE="https://archive.archlinux.org/repos/2026/12/02"
# name | image | package manager | bundles
TARGETS="ubuntu-22.04 docker.io/library/ubuntu:22.04@sha256:b000e69a50ff940390233025e7a337fb8469b509e2334fa4d018ac30f3e18cdb apt deb,appimage
ubuntu-24.04 docker.io/library/ubuntu:24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391 apt deb,appimage
debian-12 docker.io/library/debian:12@sha256:1d04200c2ece1d4d75a2a6f8e11ebce7d86a2ae28b34bb2c9cbb3ee9f4953e75 apt deb,appimage
fedora-45 docker.io/library/fedora:45@sha256:a7d72ba2745b100a3351087472e5ee7b2450af7cf331e7673007e3817612839c dnf rpm,appimage
arch docker.io/library/archlinux:latest@sha256:2c5ac1ad1892a11f26b77c0de62d15556ab4b11e97c166db9706f13e35ab77a7 pacman appimage"

# What a Linux desktop has that an AppImage leaves to it: GTK 3 and the graphics stack (the
# AppImage carries WebKitGTK and most of GTK, but by AppImage's exclude list not the libraries every
# desktop has, such as fribidi, fontconfig, X11, Mesa and ALSA). A container image is not a desktop, so the
# AppImage runs get these first; the deb and rpm runs get nothing but their own dependencies.
DESKTOP_apt="libgtk-3-0 libgl1 libegl1 libgles2 libgbm1 libasound2"
DESKTOP_dnf="gtk3 mesa-libGL mesa-libEGL libglvnd-gles mesa-libgbm alsa-lib"
DESKTOP_pacman="gtk3 mesa alsa-lib"

# What the vault check looks for: what `allmend init` (R-3.1) writes into an empty folder.
VAULT_FILES=".allmend AGENTS.md Inbox.md views"

# Exit 0 when version $1 (major.minor) is at least $2.
at_least() {
  a_major=${1%%.*}; a_minor=${1#*.}; b_major=${2%%.*}; b_minor=${2#*.}
  [ "$a_major" -gt "$b_major" ] || { [ "$a_major" -eq "$b_major" ] && [ "$a_minor" -ge "$b_minor" ]; }
}

# The verdict on one run: its label, and exit 1 when it fails the smoke.
verdict() { # <build glibc> <image glibc> <pass|fail>
  expected=yes
  case $2 in
    *[!0-9.]* | "") ;; # unknown (the run broke before it said): expected, so a failure counts
    *) at_least "$2" "$1" || expected=no ;;
  esac
  if [ "$expected" = yes ]; then
    case $3 in
      pass) echo "pass" ;;
      *) echo "FAIL"; return 1 ;;
    esac
  else
    case $3 in
      pass) echo "pass (not expected: built on glibc $1, image has $2)" ;;
      *) echo "not expected: built on glibc $1, image has $2" ;;
    esac
  fi
}

# Exit 0 when folder $1 holds every vault file.
is_vault() {
  for f in $VAULT_FILES; do
    [ -e "$1/$f" ] || { echo "missing $f in $1" >&2; return 1; }
  done
}

# This system's glibc version (major.minor).
glibc() {
  ldd --version 2>/dev/null | head -n 1 | grep -o '[0-9][0-9]*\.[0-9][0-9]*$'
}

# apt-get install, once more after fresh package lists if it fails: Ubuntu's security mirror
# publishing an update can, for a while, list versions it no longer serves (404 Not Found, as on
# 2026-12-09), which is what apt's own hint ("maybe run apt-get update") is for. Logs to $log.
apt_install() { # <apt-get install arguments>
  apt-get install -y "$@" >>"$log" 2>&1 && return 0
  echo "apt-get install failed; fresh package lists and once more" >>"$log"
  sleep "${APT_RETRY_WAIT:-30}"
  apt-get update >>"$log" 2>&1 || { tail -n 30 "$log"; return 1; }
  apt-get install -y "$@" >>"$log" 2>&1 || { tail -n 30 "$log"; return 1; }
}

# Inside the container, as root: install what the run needs, then start the app as a normal user.
inside() { # <package manager> <kind> <file>
  pm=$1 kind=$2 file=$3
  log=/smoke/install.log
  case $pm in
    apt)
      export DEBIAN_FRONTEND=noninteractive
      apt-get update >"$log" 2>&1 || { tail -n 30 "$log"; return 1; }
      if [ "$kind" = deb ]; then
        deps=$(dpkg-deb -f "$file" Depends)
        echo "the deb depends on: $deps"
        echo "$deps" | grep -q 'libwebkit2gtk-4.1' || { echo "the deb does not depend on WebKitGTK"; return 1; }
        # As the help page says: apt installs what the deb depends on (dpkg -i would not).
        apt_install "$file" || return 1
      fi
      if [ "$kind" = appimage ]; then
        # Since Ubuntu 24.04 and Debian 13 some libraries carry a `t64` suffix (the 64-bit time_t
        # transition); take that name where the release has it.
        pkgs=""
        for p in $DESKTOP_apt; do
          if apt-cache show "${p}t64" >/dev/null 2>&1; then pkgs="$pkgs ${p}t64"; else pkgs="$pkgs $p"; fi
        done
        apt_install --no-install-recommends $pkgs || return 1
      fi
      apt_install --no-install-recommends xvfb xauth || return 1
      ;;
    dnf)
      if [ "$kind" = rpm ]; then
        deps=$(rpm -qpR "$file" | tr '\n' ' ')
        echo "the rpm depends on: $deps"
        echo "$deps" | grep -q 'libwebkit2gtk-4.1' || { echo "the rpm does not depend on WebKitGTK"; return 1; }
        dnf install -y "$file" >"$log" 2>&1 || { tail -n 30 "$log"; return 1; }
      fi
      [ "$kind" = appimage ] && { dnf install -y $DESKTOP_dnf >>"$log" 2>&1 || { tail -n 30 "$log"; return 1; }; }
      dnf install -y xorg-x11-server-Xvfb xorg-x11-xauth util-linux >>"$log" 2>&1 || { tail -n 30 "$log"; return 1; }
      ;;
    pacman)
      # The base and the packages from one day of the archive: -Syyuu syncs the whole system to
      # it (downgrading what the image has newer), then the packages are installed from it.
      echo "Server = $ARCH_ARCHIVE/\$repo/os/\$arch" >/etc/pacman.d/mirrorlist
      pacman -Syyuu --noconfirm >"$log" 2>&1 || { tail -n 30 "$log"; return 1; }
      pacman -S --noconfirm --needed $DESKTOP_pacman xorg-server-xvfb xorg-xauth >>"$log" 2>&1 || { tail -n 30 "$log"; return 1; }
      ;;
  esac
  case $kind in
    appimage) chmod +x "$file"; app="$file" ;;
    *) app=allmend-app ;;
  esac
  useradd -m smoke >/dev/null 2>&1 || true
  echo "glibc $(glibc)"
  status=0
  su smoke -s /bin/sh -c '
    config=$(mktemp -d) vault=$(mktemp -d)
    XDG_CONFIG_HOME=$config APPIMAGE_EXTRACT_AND_RUN=1 timeout 20 xvfb-run -a "$0" "$vault" >/tmp/app.log 2>&1
    echo "exit $?"
    echo "folder: $(ls -A "$vault" | tr "\n" " ")"
    echo "$vault" > /tmp/vault' "$app" || status=$?
  vault=$(cat /tmp/vault 2>/dev/null || true)
  [ "$status" -eq 0 ] && [ -n "$vault" ] || { echo "the run did not complete"; return 1; }
  return 0
}

# One run on the host: a fresh container, the bundle and this script copied in, the outcome.
run_one() { # <name> <image> <pm> <kind> <file>
  name=$1 image=$2 pm=$3 kind=$4 file=$5
  container="allmend-smoke-$name-$kind-$$"
  "$DOCKER" rm -f "$container" >/dev/null 2>&1 || true
  "$DOCKER" create --name "$container" "$image" sleep infinity >/dev/null
  # shellcheck disable=SC2064 # the name is fixed now
  trap "\"$DOCKER\" rm -f \"$container\" >/dev/null 2>&1 || true" EXIT INT TERM
  "$DOCKER" start "$container" >/dev/null
  "$DOCKER" exec "$container" mkdir -p /smoke
  "$DOCKER" cp "$0" "$container:/smoke/bundle-smoke.sh" >/dev/null
  base=$(basename "$file")
  "$DOCKER" cp "$file" "$container:/smoke/$base" >/dev/null
  out=$("$DOCKER" exec "$container" sh /smoke/bundle-smoke.sh --inside "$pm" "$kind" "/smoke/$base" 2>&1) || true
  printf '%s\n' "$out" | sed "s/^/  [$name $kind] /" >&2
  image_glibc=$(printf '%s\n' "$out" | sed -n 's/^glibc //p' | tail -n 1)
  code=$(printf '%s\n' "$out" | sed -n 's/^exit //p' | tail -n 1)
  outcome=fail
  if [ "$code" = 124 ]; then
    vault=$("$DOCKER" exec "$container" cat /tmp/vault 2>/dev/null || true)
    if [ -n "$vault" ] && missing=$("$DOCKER" exec "$container" sh /smoke/bundle-smoke.sh --vault "$vault" 2>&1); then
      outcome=pass
    else
      printf '%s\n' "${missing:-no folder}" | sed "s/^/  [$name $kind] /" >&2
    fi
  fi
  if [ "$outcome" = fail ]; then
    "$DOCKER" exec "$container" sh -c 'tail -n 20 /tmp/app.log 2>/dev/null' 2>/dev/null | sed "s/^/  [$name $kind] app: /" >&2 || true
  fi
  "$DOCKER" rm -f "$container" >/dev/null 2>&1 || true
  trap - EXIT INT TERM
  echo "$outcome ${image_glibc:-unknown}"
}

case ${1:-} in
  --targets) printf '%s\n' "$TARGETS"; exit 0 ;;
  --verdict) shift; verdict "$@"; exit $? ;;
  --vault) is_vault "$2"; exit $? ;;
  --inside) shift; inside "$@"; exit $? ;;
  --apt-install) shift; log=${log:-/dev/null}; apt_install "$@"; exit $? ;;
esac

BUNDLE_DIR=${BUNDLE_DIR:-target/release/bundle}
BUILD_GLIBC=${BUILD_GLIBC:-$(glibc)}
[ -n "$BUILD_GLIBC" ] || { echo "bundle-smoke: can't tell the build's glibc; set BUILD_GLIBC" >&2; exit 2; }
command -v "$DOCKER" >/dev/null 2>&1 || { echo "bundle-smoke: needs $DOCKER (Docker or Podman)" >&2; exit 2; }

bundle() { # <kind>: the one bundle of that kind, or fail
  case $1 in
    deb) set -- "$BUNDLE_DIR"/deb/*.deb ;;
    rpm) set -- "$BUNDLE_DIR"/rpm/*.rpm ;;
    appimage) set -- "$BUNDLE_DIR"/appimage/*.AppImage ;;
  esac
  [ $# -eq 1 ] && [ -f "$1" ] || { echo "bundle-smoke: expected one bundle, found: $*" >&2; return 1; }
  echo "$1"
}

echo "bundle-smoke: bundles in $BUNDLE_DIR, built against glibc $BUILD_GLIBC"
failed=0
report=""
while read -r name image pm kinds; do
  if [ -n "${BUNDLE_SMOKE_ONLY:-}" ]; then
    case " $BUNDLE_SMOKE_ONLY " in *" $name "*) ;; *) continue ;; esac
  fi
  for kind in $(echo "$kinds" | tr ',' ' '); do
    file=$(bundle "$kind") || { failed=1; report="$report
$name $kind: FAIL (no bundle)"; continue; }
    echo "bundle-smoke: $name, $kind ($image)"
    set -- $(run_one "$name" "$image" "$pm" "$kind" "$file")
    label=$(verdict "$BUILD_GLIBC" "$2" "$1") || failed=1
    report="$report
$name $kind: $label"
  done
done <<EOF
$TARGETS
EOF

echo
echo "bundle-smoke results (pass = exit 124 and a vault in the empty folder):"
printf '%s\n' "$report" | sed '/^$/d; s/^/  /'
if [ "$failed" -ne 0 ]; then
  echo "bundle-smoke: FAILED" >&2
  exit 1
fi
echo "bundle-smoke: ok"
