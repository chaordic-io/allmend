#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# One command to install everything building and testing Allmend needs (`make setup`):
#   1. the pinned tools in mise.toml (`mise trust`, `mise install`);
#   2. the Rust components and targets in rust-toolchain.toml (rustup);
#   3. the system libraries Tauri 2 needs, through the system's package manager (sudo);
#   4. the npm dependencies, the Playwright browsers and their system packages, tauri-driver.
# Docker or Podman (the tests' containers) is only checked, never installed.
#
#   sh scripts/setup.sh              install whatever is missing, then check
#   sh scripts/setup.sh --ensure     check what building needs; if something is missing, say what
#                                    and how to install it, then ask "Install now? [Y/n]" (in a
#                                    terminal) or, without one, install only with ALLMEND_AUTO_SETUP=1
#                                    (never on CI: with CI set it only reports and fails); it installs
#                                    only what building needs: no Xvfb, Playwright browsers or
#                                    tauri-driver, which only the tests use (owner, 2026-12-07)
#   sh scripts/setup.sh --check [build]  report what is missing (exit 1 if anything is), for the
#                                    whole gate or (build) only for building the app; installs nothing
#   sh scripts/setup.sh --list <pm>  print the build's system packages for apt, dnf or pacman
#   sh scripts/setup.sh --ci-apt-update  CI's `apt-get update` (every workflow step that installs
#                                    with apt calls it): drops the runner image's sources that fail
#                                    first, then updates
#
# Every target that builds the app runs `--ensure` first (`make tools`), so a build never depends on
# what an earlier command left on the machine.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OS_RELEASE=${OS_RELEASE:-/etc/os-release}   # a test points this at a fixture

# Tauri 2's Linux prerequisites, per package manager (https://v2.tauri.app/start/prerequisites/).
# apt is the list CI and the main development machine use (.github/workflows/check.yml and
# release.yml install the same; scripts/setup.test.sh checks it); dnf and
# pacman follow Tauri's page and have not been run here.
APT_BUILD="libwebkit2gtk-4.1-dev build-essential file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev pkg-config"
# The end-to-end suites and the AppImage check run without a display under Xvfb. The gate's OS
# keychain test runs a Secret Service of its own (gnome-keyring on a private bus,
# crates/vault-core/tests/os_keychain.rs).
APT_E2E="xvfb webkit2gtk-driver locales gnome-keyring"
DNF_BUILD="webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel librsvg2-devel libxdo-devel gcc gcc-c++ make"
DNF_E2E="xorg-x11-server-Xvfb gnome-keyring"
PACMAN_BUILD="webkit2gtk-4.1 base-devel curl wget file openssl appmenu-gtk-module libappindicator-gtk3 librsvg xdotool"
PACMAN_E2E="xorg-server-xvfb gnome-keyring"

# The tools mise.toml pins, by the command each provides: what building the app needs (its
# bundles: cargo-about writes their third-party notices, R-3.6.145), and what only the gate
# (`make check`) needs.
BUILD_BINS="cargo node npm wasm-bindgen cargo-about"
GATE_BINS="uv cargo-deny cargo-llvm-cov"
# Building the app needs only the WebAssembly target besides the host's; rust-toolchain.toml's
# other targets are for the mobile and cross builds.
BUILD_TARGETS="wasm32-unknown-unknown"

missing=""
missing_pkgs=""
note_missing() { missing="$missing
  - $1"; }
say() { printf '==> %s\n' "$*"; }

# The package manager: apt, dnf, pacman, brew (macOS), windows (Git Bash, MSYS, Cygwin: no
# package manager this script drives) or "" (an unknown Linux).
package_manager() {
  case "$(uname -s)" in
    Darwin) echo brew; return ;;
    MINGW* | MSYS* | CYGWIN*) echo windows; return ;;
  esac
  ids=""
  if [ -r "$OS_RELEASE" ]; then
    ids=$(sed -n 's/^ID=//p; s/^ID_LIKE=//p' "$OS_RELEASE" | tr -d '"' | tr '\n' ' ')
  fi
  for id in $ids; do
    case "$id" in
      debian | ubuntu) echo apt; return ;;
      fedora | rhel | centos) echo dnf; return ;;
      arch) echo pacman; return ;;
    esac
  done
  echo ""
}

build_packages() {
  case "$1" in
    apt) echo "$APT_BUILD" ;;
    dnf) echo "$DNF_BUILD" ;;
    pacman) echo "$PACMAN_BUILD" ;;
    *) echo "" ;;
  esac
}

# The value of `key = [...]` (or `key = "..."`) in rust-toolchain.toml, as words.
toolchain_value() {
  sed -n "s/^$1 *= *//p" "$ROOT/rust-toolchain.toml" | tr -d '[]",' | tr -s ' '
}

installed() { # installed <pm> <package>
  case "$1" in
    apt) dpkg-query -W -f='${Status}' "$2" 2>/dev/null | grep -q 'install ok installed' ;;
    dnf) rpm -q "$2" >/dev/null 2>&1 ;;
    pacman) pacman -Q "$2" >/dev/null 2>&1 ;;
    *) return 1 ;;
  esac
}

missing_packages() { # missing_packages <pm> <packages…>
  pm=$1; shift
  out=""
  for p in "$@"; do installed "$pm" "$p" || out="$out $p"; done
  echo "$out"
}

on_path() { command -v "$1" >/dev/null 2>&1; }

# Puts mise's tools on PATH for this script, whether or not the shell activates mise.
# Not on Windows (Git Bash, MSYS, Cygwin): mise prints C:\ paths there and PATH is ';'-separated,
# so a ':' join would break PATH; mise-action or `mise activate` puts the tools on PATH there.
mise_path() {
  case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) return 0 ;;
  esac
  if on_path mise; then
    paths=$(cd "$ROOT" && mise bin-paths 2>/dev/null | paste -sd: -) || paths=""
    [ -n "$paths" ] && PATH="$paths:$PATH" && export PATH
  fi
  return 0
}

check() { # check build|all
  scope=$1
  missing=""
  missing_pkgs=""
  if ! on_path mise; then
    note_missing "mise: install it once (https://mise.jdx.dev/getting-started.html), then run make setup"
    return
  fi
  mise_path
  bins=$BUILD_BINS
  [ "$scope" = all ] && bins="$BUILD_BINS $GATE_BINS"
  for b in $bins; do
    on_path "$b" || note_missing "$b (from mise.toml)"
  done
  if on_path rustup; then
    ch=$(toolchain_value channel)
    have_c=$(rustup component list --toolchain "$ch" --installed 2>/dev/null || true)
    components=""
    [ "$scope" = all ] && components=$(toolchain_value components)
    for c in $components; do
      # rustup lists a preview component under its plain name (llvm-tools-preview → llvm-tools-<host>).
      echo "$have_c" | grep -q "^${c%-preview}-" || note_missing "Rust component $c ($ch)"
    done
    have_t=$(rustup target list --toolchain "$ch" --installed 2>/dev/null || true)
    targets=$BUILD_TARGETS
    [ "$scope" = all ] && targets=$(toolchain_value targets)
    for t in $targets; do
      echo "$have_t" | grep -qx "$t" || note_missing "Rust target $t ($ch)"
    done
  else
    note_missing "rustup (mise's rust uses it)"
  fi
  pm=$(package_manager)
  case "$pm" in
    apt | dnf | pacman)
      # shellcheck disable=SC2046 # the list is words on purpose
      missing_pkgs=$(missing_packages "$pm" $(build_packages "$pm"))
      for p in $missing_pkgs; do note_missing "system package $p"; done
      ;;
    brew) xcode-select -p >/dev/null 2>&1 || note_missing "Xcode command line tools (xcode-select --install)" ;;
    windows) say "Windows: install Tauri 2's prerequisites by hand, the Microsoft C++ Build Tools and WebView2 (https://v2.tauri.app/start/prerequisites/)" ;;
    *) say "Unknown Linux distribution: install Tauri 2's prerequisites by hand (https://v2.tauri.app/start/prerequisites/)" ;;
  esac
}

install_command() { # install_command <pm>: the command that installs system packages
  case "$1" in
    apt) echo "sudo apt-get install -y" ;;
    dnf) echo "sudo dnf install -y" ;;
    pacman) echo "sudo pacman -S --needed" ;;
  esac
}

report() {
  if [ -n "$missing" ]; then
    printf 'Missing:%s\n' "$missing" >&2
    if [ -n "$missing_pkgs" ]; then
      printf 'The system packages alone: %s%s\n' "$(install_command "$(package_manager)")" "$missing_pkgs" >&2
    fi
    printf 'Everything at once: make setup\n' >&2
    return 1
  fi
  say "Everything the build needs is installed."
}

install() { # install build|all: what building needs (`--ensure`), or everything (`make setup`)
  scope=${1:-all}
  if ! on_path mise; then
    # mise is packaged by Arch (extra/mise) and Homebrew; elsewhere it is installed by hand once.
    case "$(package_manager)" in
      pacman) say "mise (sudo pacman)"; sudo pacman -S --needed --noconfirm mise ;;
      brew) on_path brew && { say "mise (brew)"; brew install mise; } ;;
    esac
  fi
  if ! on_path mise; then
    echo "mise is not installed. Install it once (https://mise.jdx.dev/getting-started.html)," >&2
    echo "open a new shell, then run make setup again." >&2
    exit 1
  fi
  cd "$ROOT"
  # The make targets this runs check for tools first (`make tools`); this tells them setup is
  # already running, so a check that still fails can't start setup again.
  ALLMEND_SETUP=1
  export ALLMEND_SETUP
  # System packages first: mise builds some of its tools with the C compiler they bring.
  pm=$(package_manager)
  case "$pm" in
    apt)
      # shellcheck disable=SC2086
      e2e=$APT_E2E
      [ "$scope" = build ] && e2e=""
      need=$(missing_packages apt $APT_BUILD $e2e)
      if [ -n "$need" ]; then
        say "System packages (sudo apt-get):$need"
        sudo apt-get update
        # shellcheck disable=SC2086
        sudo apt-get install -y $need
      fi
      ;;
    dnf | pacman)
      if [ "$pm" = dnf ]; then extra=$DNF_E2E; else extra=$PACMAN_E2E; fi
      [ "$scope" = build ] && extra=""
      # shellcheck disable=SC2046,SC2086
      need=$(missing_packages "$pm" $(build_packages "$pm") $extra)
      if [ -n "$need" ]; then
        say "System packages (sudo $pm):$need"
        # shellcheck disable=SC2086
        if [ "$pm" = dnf ]; then
          sudo dnf install -y $need
        else
          # No -Syu here: a full system upgrade is the owner's to run. A stale package database
          # shows as "failed retrieving file"; then run `sudo pacman -Syu` and make setup again.
          sudo pacman -S --needed --noconfirm $need
        fi
      fi
      [ "$scope" = all ] && say "The end-to-end suites' system packages are set up for apt only; see .agents/ENVIRONMENT.md"
      ;;
    brew)
      xcode-select -p >/dev/null 2>&1 || { say "Xcode command line tools"; xcode-select --install || true; }
      ;;
    windows) say "Windows: install Tauri 2's prerequisites by hand, the Microsoft C++ Build Tools and WebView2 (https://v2.tauri.app/start/prerequisites/)" ;;
    *) say "Unknown Linux distribution: install Tauri 2's prerequisites by hand (https://v2.tauri.app/start/prerequisites/)" ;;
  esac

  say "Pinned tools (mise.toml)"
  mise trust --quiet "$ROOT/mise.toml"
  mise install
  mise_path

  ch=$(toolchain_value channel)
  say "Rust $ch components and targets (rust-toolchain.toml)"
  rustup toolchain install "$ch" --profile minimal
  # shellcheck disable=SC2046
  rustup component add --toolchain "$ch" $(toolchain_value components)
  # shellcheck disable=SC2046
  rustup target add --toolchain "$ch" $(toolchain_value targets)

  say "npm dependencies"
  make --no-print-directory -C "$ROOT" app/node_modules/.package-lock.json crates/vault-wasm/js/node_modules/.package-lock.json

  if [ "$scope" = build ]; then
    check build
    report
    say "The tests' own packages (Xvfb, the Playwright browsers, tauri-driver) were left out: make setup installs them."
    return
  fi

  say "Playwright browsers (end-to-end suites)"
  (cd "$ROOT/app" && npx playwright install chromium webkit)
  if [ "$pm" = apt ]; then
    (cd "$ROOT/app" && sudo env "PATH=$PATH" npx playwright install-deps chromium webkit)
  fi
  if [ "$(uname -s)" = Linux ]; then
    say "tauri-driver (desktop end-to-end suite)"
    make --no-print-directory -C "$ROOT" "$ROOT/target/tools/bin/tauri-driver"
  fi

  if ! on_path docker && ! on_path podman; then
    say "Note: the tests need Docker or Podman, which this does not install."
  fi
  check all
  report
}

ensure() {
  check build
  report >/dev/null 2>&1 && return 0
  report || true
  # CI never installs on its own (E6): a release or check runner gets exactly what its workflow
  # installs and pins, so a missing prerequisite fails the job instead of being fetched.
  if [ -n "${CI:-}" ]; then
    echo "CI is set, so nothing was installed: the workflow must install it." >&2
    exit 1
  fi
  if [ -t 0 ] && [ -t 2 ]; then
    printf 'Install what building needs now (system packages need sudo)? [Y/n] ' >&2
    read -r answer || answer=n
    case "$answer" in
      "" | y | Y | yes | Yes) install build ;;
      *) exit 1 ;;
    esac
  elif [ "${ALLMEND_AUTO_SETUP:-}" = 1 ]; then
    install build
  else
    echo "Not a terminal, so nothing was installed (ALLMEND_AUTO_SETUP=1 installs without asking)." >&2
    exit 1
  fi
}

# CI's `apt-get update`, the one place every workflow's apt step goes through. The runner image's
# own packages.microsoft.com source answered 403 on 2026-12-13 and failed `apt-get update`, though
# nothing CI installs comes from it, so it is dropped first. APT_SOURCES_DIR: a test's fixture.
ci_apt_update() {
  sources=${APT_SOURCES_DIR:-/etc/apt/sources.list.d}
  for f in "$sources"/*; do
    [ -f "$f" ] && grep -q packages.microsoft.com "$f" && sudo rm -f "$f"
  done
  sudo apt-get update
}

case "${1:-}" in
  --ci-apt-update) ci_apt_update ;;
  --check) check "${2:-all}"; report ;;
  --ensure) ensure ;;
  --list) build_packages "${2:-}" ;;
  --package-manager) package_manager ;;
  "") install ;;
  *) echo "usage: sh scripts/setup.sh [--ensure | --check [build] | --list apt|dnf|pacman | --ci-apt-update]" >&2; exit 2 ;;
esac
