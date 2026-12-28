#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The setup script's own test (`make setup-test`, part of `make check`): the package manager is
# found from os-release (ID and ID_LIKE), the apt list is CI's, and a machine without mise is told
# to run `make setup` instead of failing later inside the build.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
setup="$here/setup.sh"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
fail() { echo "setup.test: $*" >&2; exit 1; }

if [ "$(uname -s)" = Linux ]; then
  pm() { printf '%s\n' "$1" > "$dir/os-release"; OS_RELEASE="$dir/os-release" sh "$setup" --package-manager; }
  [ "$(pm 'ID=ubuntu')" = apt ] || fail "Ubuntu is apt"
  [ "$(pm 'ID=linuxmint
ID_LIKE="ubuntu debian"')" = apt ] || fail "an Ubuntu derivative is apt (ID_LIKE)"
  [ "$(pm 'ID=fedora')" = dnf ] || fail "Fedora is dnf"
  [ "$(pm 'ID="rocky"
ID_LIKE="rhel centos fedora"')" = dnf ] || fail "a RHEL derivative is dnf"
  [ "$(pm 'ID=endeavouros
ID_LIKE=arch')" = pacman ] || fail "an Arch derivative is pacman"
  [ "$(pm 'ID=nixos')" = "" ] || fail "an unknown distribution has no package manager"
fi

# CI installs the same apt packages for building the app as the script does (the gate adds xvfb,
# and gnome-keyring for the OS keychain test).
want=$(sh "$setup" --list apt)
for wf in check release; do
  sed -n 's/.*sudo apt-get install -y \(libwebkit2gtk.*\)/\1/p' "$here/../.github/workflows/$wf.yml" |
    sed 's/ xvfb gnome-keyring$//' | while IFS= read -r ci; do
      [ "$ci" = "$want" ] || fail "$wf.yml installs '$ci', scripts/setup.sh '$want'"
    done
done

# CI's apt-get update goes through one place, `setup.sh --ci-apt-update`: it drops the runner
# image's Microsoft source (it answered 403 on 2026-12-13 and failed the desktop job on
# ubuntu-24.04, though nothing comes from it), leaves every other source, and then updates.
printf 'deb https://packages.microsoft.com/ubuntu/24.04/prod noble main\n' > "$dir/microsoft-prod.list"
mkdir "$dir/sources" "$dir/sudobin"
mv "$dir/microsoft-prod.list" "$dir/sources/"
printf 'deb http://archive.ubuntu.com/ubuntu noble main\n' > "$dir/sources/ubuntu.list"
printf '#!/bin/sh\necho "$*" >> "%s"\n[ "$1" = rm ] && shift 2 && command rm -f "$@"\nexit 0\n' "$dir/apt.log" > "$dir/sudobin/sudo"
chmod +x "$dir/sudobin/sudo"
APT_SOURCES_DIR="$dir/sources" PATH="$dir/sudobin:$PATH" sh "$setup" --ci-apt-update || fail "--ci-apt-update failed"
[ "$(cat "$dir/apt.log")" = "rm -f $dir/sources/microsoft-prod.list
apt-get update" ] || fail "--ci-apt-update does not drop the Microsoft source and then update: $(cat "$dir/apt.log")"
[ -f "$dir/sources/ubuntu.list" ] || fail "--ci-apt-update dropped a source other than Microsoft's"
[ -f "$dir/sources/microsoft-prod.list" ] && fail "--ci-apt-update left the Microsoft source"
# Without a Microsoft source it only updates.
rm "$dir/apt.log"
APT_SOURCES_DIR="$dir/sources" PATH="$dir/sudobin:$PATH" sh "$setup" --ci-apt-update || fail "--ci-apt-update failed without a Microsoft source"
[ "$(cat "$dir/apt.log")" = "apt-get update" ] || fail "--ci-apt-update without a Microsoft source: $(cat "$dir/apt.log")"
# No workflow runs apt-get update itself, and every apt-get install comes right after the call.
for f in "$here"/../.github/workflows/*.yml; do
  grep -q "apt-get update" "$f" && fail "$(basename "$f") runs apt-get update itself, not through setup.sh --ci-apt-update"
  awk -v wf="$(basename "$f")" '
    /sudo apt-get install/ && prev !~ /^ *sh scripts\/setup\.sh --ci-apt-update( |$)/ { print wf ": apt-get install without setup.sh --ci-apt-update just before it: " $0; bad = 1 }
    { prev = $0 } END { exit bad }' "$f" >&2 || fail "a workflow installs with apt without --ci-apt-update first"
done

# The gate's job installs every target rust-toolchain.toml lists, and `make portability` checks
# exactly those, both read from that file: CI's gate once installed WebAssembly alone, and
# portability failed for want of the Android target (2026-12-11).
grep -q "^      - run: rustup target add \$(sed -n 's/^targets \*= \*//p' rust-toolchain.toml | tr -d '\[\]\",')$" \
  "$here/../.github/workflows/check.yml" || fail "check.yml's gate does not install rust-toolchain.toml's targets"
toolchain_targets=$(sed -n 's/^targets *= *//p' "$here/../rust-toolchain.toml" | tr -d '[]",' | tr -s ' ' '\n' | sed '/^$/d' | sort)
[ -n "$toolchain_targets" ] || fail "rust-toolchain.toml lists no targets"
if command -v make >/dev/null 2>&1; then
  portable=$(make -s --no-print-directory -C "$here/.." print-PORTABLE_TARGETS |
    tr -s ' ' '\n' | sed '/^$/d' | sort)
  [ "$portable" = "$toolchain_targets" ] ||
    fail "make portability checks '$(echo $portable)', rust-toolchain.toml lists '$(echo $toolchain_targets)'"
fi

# Without mise: --check names it and says to run make setup, and fails.
mkdir "$dir/bin"
for t in sh sed tr uname paste grep cat printf dirname head; do
  p=$(command -v "$t" 2>/dev/null) && ln -s "$p" "$dir/bin/$t"
done
if out=$(PATH="$dir/bin" sh "$setup" --check 2>&1); then fail "--check passed without mise"; fi
echo "$out" | grep -q "mise" || fail "--check does not name mise: $out"
echo "$out" | grep -q "make setup" || fail "--check does not say make setup: $out"
# With mise but without the pinned tools: --check build names the missing build tool.
printf '#!/bin/sh\nexit 0\n' > "$dir/bin/mise"
chmod +x "$dir/bin/mise"
if out=$(PATH="$dir/bin" sh "$setup" --check build 2>&1); then fail "--check build passed without cargo"; fi
echo "$out" | grep -q "wasm-bindgen (from mise.toml)" || fail "--check build does not name wasm-bindgen: $out"
# The bundles' third-party notices need cargo-about (R-3.6.145).
echo "$out" | grep -q "cargo-about (from mise.toml)" || fail "--check build does not name cargo-about: $out"

# --ensure outside a terminal (CI, a pipe): says what is missing and how to install it, installs
# nothing, and fails, unless ALLMEND_AUTO_SETUP=1 asks it to install.
# (CI unset: on a CI runner, CI=true takes the branch tested below.)
# (ALLMEND_AUTO_SETUP unset too: a developer may have it exported, and this case is the default.)
if out=$(unset CI ALLMEND_AUTO_SETUP; PATH="$dir/bin" sh "$setup" --ensure 2>&1 </dev/null); then fail "--ensure passed with tools missing"; fi
echo "$out" | grep -q "Everything at once: make setup" || fail "--ensure does not name make setup: $out"
echo "$out" | grep -q "Not a terminal, so nothing was installed" || fail "--ensure does not say it installed nothing: $out"

# ALLMEND_AUTO_SETUP=1 without CI does install, without asking: a stub sudo only logs what it is
# given and fails, so the install stops at its first step (the system packages) and nothing is
# installed for real. Linux only: the os-release fixture picks apt there, while macOS takes the
# brew branch, which never calls sudo.
if [ "$(uname -s)" = Linux ]; then
  printf '#!/bin/sh\necho "$*" >> "%s"\nexit 1\n' "$dir/sudo.log" > "$dir/bin/sudo"
  chmod +x "$dir/bin/sudo"
  printf 'ID=ubuntu\n' > "$dir/os-release-auto"
  (unset CI; ALLMEND_AUTO_SETUP=1 OS_RELEASE="$dir/os-release-auto" PATH="$dir/bin" sh "$setup" --ensure </dev/null >/dev/null 2>&1) &&
    fail "--ensure with ALLMEND_AUTO_SETUP=1 passed although the stub sudo failed"
  grep -q "^apt-get" "$dir/sudo.log" 2>/dev/null || fail "--ensure with ALLMEND_AUTO_SETUP=1 did not start the install"
  # It installs only what building needs; make setup (no argument) adds the tests' packages
  # (owner, 2026-12-07: `make bundles` installed Xvfb and xauth). A stub sudo that succeeds lets
  # the system-package step run to its install line; the steps after it fail on the stubs.
  printf '#!/bin/sh\necho "$*" >> "%s"\nexit 0\n' "$dir/sudo-ok.log" > "$dir/bin/sudo"
  (unset CI; ALLMEND_AUTO_SETUP=1 OS_RELEASE="$dir/os-release-auto" PATH="$dir/bin" sh "$setup" --ensure </dev/null >/dev/null 2>&1) || true
  grep -q "^apt-get install -y libwebkit2gtk-4.1-dev" "$dir/sudo-ok.log" || fail "--ensure did not install the build packages: $(cat "$dir/sudo-ok.log")"
  grep -q "xvfb" "$dir/sudo-ok.log" && fail "--ensure installed the tests' packages: $(cat "$dir/sudo-ok.log")"
  rm "$dir/sudo-ok.log"
  (unset CI; OS_RELEASE="$dir/os-release-auto" PATH="$dir/bin" sh "$setup" </dev/null >/dev/null 2>&1) || true
  grep -q "^apt-get install -y .* xvfb " "$dir/sudo-ok.log" || fail "make setup did not install Xvfb: $(cat "$dir/sudo-ok.log")"
  rm "$dir/bin/sudo"
fi

# With CI set it never installs, even with ALLMEND_AUTO_SETUP=1: the workflow installs and pins
# what the runner needs, so a missing prerequisite fails the job instead of being fetched (E6).
# Run on a known and an unrecognised distribution (os-release fixtures, so the host's own does not
# decide the output): the hint to install Tauri's prerequisites by hand is a `==> ` line but no
# install; any other `==> ` line is a step of the install.
printf 'ID=gentoo\n' > "$dir/os-release-unknown"
printf 'ID=ubuntu\n' > "$dir/os-release-known"
for os_release in "$dir/os-release-known" "$dir/os-release-unknown"; do
  if out=$(CI=true ALLMEND_AUTO_SETUP=1 OS_RELEASE="$os_release" PATH="$dir/bin" sh "$setup" --ensure 2>&1 </dev/null); then
    fail "--ensure in CI passed with tools missing"
  fi
  echo "$out" | grep -q "CI is set, so nothing was installed" || fail "--ensure in CI does not say it installed nothing: $out"
  echo "$out" | grep "==> " | grep -v "==> Unknown Linux distribution" | grep -qv "==> Windows: install" && fail "--ensure in CI started installing: $out"
done

# On Windows (Git Bash) it names Windows' own prerequisites, not an unknown Linux (the Windows
# desktop job said "Unknown Linux distribution", 2026-12-04).
mkdir -p "$dir/winbin"
printf '#!/bin/sh\necho MINGW64_NT-10.0-26100\n' > "$dir/winbin/uname"
chmod +x "$dir/winbin/uname"
out=$(CI=true ALLMEND_AUTO_SETUP=1 PATH="$dir/winbin:$dir/bin" sh "$setup" --ensure 2>&1 </dev/null) || true
echo "$out" | grep -q "==> Windows: install Tauri 2's prerequisites by hand" || fail "--ensure on Windows does not name Windows: $out"
echo "$out" | grep -q "Unknown Linux distribution" && fail "--ensure on Windows calls it an unknown Linux: $out"

# In a terminal it asks, and "n" installs nothing and fails (util-linux `script` gives the terminal).
if [ "$(uname -s)" = Linux ] && command -v script >/dev/null 2>&1; then
  out=$(printf 'n\n' | script -qec "env -u CI -u ALLMEND_AUTO_SETUP PATH='$dir/bin' sh '$setup' --ensure" /dev/null 2>&1) &&
    fail "--ensure answered no passed"
  echo "$out" | grep -q "Install what building needs now (system packages need sudo)? \[Y/n\]" ||
    fail "--ensure in a terminal does not ask: $out"
  echo "$out" | grep -q "==> Pinned tools" && fail "--ensure installed after no: $out"
fi

if [ "$(uname -s)" = Linux ]; then
  # Missing system packages are listed with the package manager's own install command.
  printf 'ID=cachyos\nID_LIKE=arch\n' > "$dir/os-release"
  printf '#!/bin/sh\nexit 1\n' > "$dir/bin/pacman"
  chmod +x "$dir/bin/pacman"
  out=$(OS_RELEASE="$dir/os-release" PATH="$dir/bin" sh "$setup" --check build 2>&1 || true)
  echo "$out" | grep -q "The system packages alone: sudo pacman -S --needed webkit2gtk-4.1 " ||
    fail "--check does not give pacman's command: $out"
  rm "$dir/bin/pacman"
fi

# mise's tools go on PATH, but not on Windows (Git Bash, MSYS, Cygwin), where mise prints C:\
# paths and PATH is ';'-separated: a ':' join there would break PATH.
mkdir "$dir/win" "$dir/mbin"
for t in sh sed tr paste grep cat printf dirname head; do
  p=$(command -v "$t" 2>/dev/null) && ln -s "$p" "$dir/win/$t"
done
printf '#!/bin/sh\n[ "$1" = bin-paths ] && echo "%s"\nexit 0\n' "$dir/mbin" > "$dir/win/mise"
printf '#!/bin/sh\nexit 0\n' > "$dir/mbin/wasm-bindgen"
chmod +x "$dir/win/mise" "$dir/mbin/wasm-bindgen"
uname_is() { printf '#!/bin/sh\necho %s\n' "$1" > "$dir/win/uname"; chmod +x "$dir/win/uname"; }
uname_is Linux
out=$(OS_RELEASE=/nonexistent PATH="$dir/win" sh "$setup" --check build 2>&1 || true)
echo "$out" | grep -q "wasm-bindgen (from mise.toml)" && fail "mise's tools are not put on PATH: $out"
for os in MINGW64_NT-10.0 MSYS_NT-10.0 CYGWIN_NT-10.0; do
  uname_is "$os"
  out=$(OS_RELEASE=/nonexistent PATH="$dir/win" sh "$setup" --check build 2>&1 || true)
  echo "$out" | grep -q "wasm-bindgen (from mise.toml)" || fail "mise's paths are joined into PATH on $os: $out"
done
# The Makefile likewise: mise's paths first on PATH, except on Windows (OS=Windows_NT).
if command -v make >/dev/null 2>&1; then
  mk_path() { PATH="$dir/win:$PATH" make -s --no-print-directory -C "$here/.." "$@" print-PATH; }
  rm "$dir/win/uname"
  case "$(mk_path)" in "$dir/mbin:$dir/win:"*) ;; *) fail "make does not put mise's tools first on PATH: $(mk_path)" ;; esac
  [ "$(mk_path OS=Windows_NT)" = "$dir/win:$PATH" ] || fail "make changes PATH on Windows: $(mk_path OS=Windows_NT)"
fi

if command -v make >/dev/null 2>&1; then
  mk_var() { make -s --no-print-directory -C "$here/.." "$@"; }
  # release.yml's desktop matrix builds each OS's bundles with the formats `make bundles` builds there
  # and finds them in the folder it leaves them in (BUNDLE_FORMATS, BUNDLE_OUT), so the release
  # builds what `make bundles` and `make bundle-smoke` checked on a developer's machine. Windows has
  # no `make bundles`; its folder is checked all the same.
  rows=$(awk '/^  desktop:/ { on = 1; next } /^  [a-z]/ { on = 0 }
    on && /- os:/ { os = $NF } on && /bundles:/ { b = $NF } on && /target:/ { t = $NF; gsub(/"/, "", t) }
    on && /out:/ { print os, b, (t == "" ? "-" : t), $NF }' "$here/../.github/workflows/release.yml")
  [ "$(echo "$rows" | grep -c .)" -eq 3 ] || fail "release.yml's desktop matrix: expected 3 rows, read '$rows'"
  echo "$rows" | while read -r os formats target out; do
    [ "$target" = - ] && target=""
    case $os in ubuntu-*) uname=Linux ;; macos-*) uname=Darwin ;; windows-*) uname="" ;; *) fail "release.yml: unknown runner $os" ;; esac
    if [ -n "$uname" ]; then
      want=$(mk_var print-BUNDLE_FORMATS BUNDLE_OS="$uname")
      [ "$formats" = "$want" ] || fail "release.yml builds '$formats' on $os, make bundles '$want'"
    fi
    want=$(mk_var print-BUNDLE_OUT BUNDLE_TARGET="$target")
    [ "$out" = "$want" ] || fail "release.yml takes $os's bundles from '$out', make bundles leaves them in '$want'"
  done || exit 1
  # The smoke scripts read the bundles from BUNDLE_DIR when it is set; `make bundle-smoke` passes a
  # BUNDLE_DIR from the environment through unchanged (a makefile variable of that name would
  # replace it, and an earlier build in the default folder would be smoke-tested instead).
  for os in Linux Darwin; do
    got=$(cd "$here/.." && BUNDLE_DIR=/elsewhere/bundles make -s --no-print-directory bundle-smoke BUNDLE_OS="$os" BUNDLE_SMOKE='printenv BUNDLE_DIR')
    [ "$got" = /elsewhere/bundles ] || fail "make bundle-smoke on $os gave the scripts BUNDLE_DIR '$got', not the one set"
  done
  # On a Mac, `make bundles` puts Apple's own tools first on the bundler's PATH (scripts/apple-tools.sh).
  # When that script fails or prints nothing the build stops, instead of going on with an empty first
  # PATH entry (the current folder) and a Python `xattr` that has no -r.
  mkdir "$dir/stub"
  printf '#!/bin/sh\necho "npx CI=$CI PATH=$PATH"\n' > "$dir/stub/npx"
  chmod +x "$dir/stub/npx"
  bundle() { line=$(mk_var -n bundles BUNDLE_OS=Darwin APPLE_TOOLS="$1" | tail -n 1); (cd "$here/.." && PATH="$dir/stub:$PATH" sh -c "$line" 2>&1); }
  for broken in false echo; do
    if out=$(bundle "$broken"); then fail "make bundles went on when apple-tools '$broken' failed: $out"; fi
    case $out in *npx*) fail "make bundles ran the bundler when apple-tools '$broken' failed: $out" ;; esac
  done
  out=$(bundle "echo /apple") || fail "make bundles stopped with apple-tools working: $out"
  case $out in "npx CI=true PATH=/apple:$dir/stub:"*) ;; *) fail "make bundles does not put Apple's tools first: $out" ;; esac
fi

# The Makefile runs the check before building the WebAssembly modules and before each npm install,
# so no build starts on a machine that lacks something (the build used to depend on what an
# earlier `make check` had left behind).
mk="$here/../Makefile"
grep -q '^wasm: tools ' "$mk" || fail "make wasm does not run make tools first"
[ "$(grep -c '| tools$' "$mk")" -ge 2 ] || fail "the npm installs do not run make tools first"
for t in bundles app-build app-e2e-desktop app-e2e-web; do
  grep -q "^$t:.* wasm" "$mk" || fail "make $t does not build the WebAssembly modules first"
done
echo "setup.test: ok"
