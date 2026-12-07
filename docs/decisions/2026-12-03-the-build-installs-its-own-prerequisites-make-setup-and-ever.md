---
title: 'The build installs its own prerequisites: make setup, and every build target checks first'
date: 2026-12-03
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [infra]                # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: [scripts/setup.test.sh]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

`make bundles` failed on a second machine (Arch/CachyOS), one missing piece at a time. First a
stale WebAssembly module: `make bundles` didn't build `crates/vault-wasm/pkg` or
`crates/pdf-wasm/pkg` and only worked where an earlier `make check` had left them. Then
`wasm-bindgen: command not found`, because mise wasn't active in the shell. Then the missing
WebKitGTK libraries. Because every bundle has the same file name, the AppImage left from 30
November looked like the new build. The product owner: "if we detect something not installed, we
should install all with a single command if possible", and "should not rely on state of the
machine!" (2026-12-03).

## Decision

- **`make setup`** (`scripts/setup.sh`) installs everything building and testing needs:
  - the tools pinned in `mise.toml` (`mise trust`, `mise install`);
  - every component and target in `rust-toolchain.toml`, added explicitly, because mise's
    `RUSTUP_TOOLCHAIN` stops rustup from adding them;
  - Tauri 2's system libraries, through apt, dnf or pacman with sudo (the distribution comes from
    `/etc/os-release`, `ID` and `ID_LIKE`);
  - the npm packages, the Playwright browsers (and, on apt, their system packages) and tauri-driver.
  It installs mise itself where a package manager has it (Arch: pacman; macOS: Homebrew). Docker
  or Podman is only reported, never installed.
- **Every build target checks first.** `make tools` runs `setup.sh --ensure`, which checks
  what building needs. If something is missing, it lists each item, gives the package manager's
  own command for the system packages (`sudo pacman -S --needed …`) and `make setup` for all of
  it, then asks "Install now? [Y/n]". Outside a terminal (CI, a pipe) it installs nothing and
  fails, unless `ALLMEND_AUTO_SETUP=1` is set, so no unattended sudo ever starts (owner,
  2026-12-03: "give an error message that tells developers what to install, or prompts them to
  install it"). `wasm` depends on it, and so does every npm install (an
  order-only prerequisite). `bundles`, `app-build`, `app-e2e-web` and `app-e2e-desktop` all build
  the WebAssembly modules fresh (`wasm` is phony). `bundles` deletes `target/release/bundle` first.
- **mise's tools are on every recipe's PATH** (`mise bin-paths`, expanded per recipe), whether or
  not the shell activates mise, and even when setup installed them earlier in the same run.
- **One package list.** The apt build list lives only in the script. `setup.test.sh` checks that
  `check.yml` and `release.yml` install the same packages, and that the Makefile wiring above stays
  in place.
- **The release workflow builds the WebAssembly modules** (`make wasm`) before `tauri build`. It
  had the same gap.

## Alternatives turned down

- **Only checking, and telling the person what to install:** the owner asked for one command that
  installs. The message is kept, as the first thing the prompt shows.
- **Installing without asking:** the first version did this. It ran sudo in the middle of a build
  without asking, and in CI as well.
- **Building the bundles inside a container:** the most hermetic option, but the desktop end-to-end
  suites need the host's WebKit and display anyway. A container also adds a daemon to the build of
  a desktop app. It can be added later, for releases.
- **Installing mise with `curl … | sh` everywhere:** this runs an unpinned remote script with the
  user's rights (E6). It is used only through a package manager that has mise; elsewhere, mise is
  the one thing installed by hand.
- **`pacman -Syu` inside setup:** a full system upgrade is the machine owner's call. Setup uses
  `-S --needed` and says to run `-Syu` if the package database is stale.

## Conventions taken during the build

- `--check build` requires only what building the app needs: cargo, node, npm, wasm-bindgen, the
  wasm32 target and the system libraries. The full `--check` also covers the gate's tools (uv,
  cargo-deny, cargo-llvm-cov), the Rust components and every target in `rust-toolchain.toml`.
  This keeps the CI desktop jobs on macOS and Windows, which lack the cross targets, from starting
  setup.
- CI never installs on its own: with `CI` set, `--ensure` reports what is missing and fails, even
  with `ALLMEND_AUTO_SETUP=1`. Each workflow installs and pins what its job needs (the wasm32
  target with `rustup target add`), so a release is never built with browsers, root
  `playwright install-deps` or tauri-driver fetched by setup on the runner (E6; review finding,
  2026-12-03).
- On Windows (`OS=Windows_NT` in make; MINGW, MSYS or Cygwin in `uname -s`), neither the Makefile
  nor setup.sh puts mise's paths on PATH: mise prints `C:\` paths there and PATH is ';'-separated,
  so a ':' join would break it. mise-action or `mise activate` sets PATH there.
- `xvfb` is an end-to-end package, not a build package. CI's desktop and release jobs install the
  build list without it.
- The dnf and pacman lists follow Tauri's prerequisites page (https://v2.tauri.app/start/prerequisites/,
  read 2026-12-03). They have not been run on those distributions here.

## Amended 2026-12-07

Product owner: "Why is xorg and xauth-server dependencies installed during make bundles?", then
"make bundles installs only what building needs: yes". A build target's `--ensure` used to run
the whole of `make setup` when anything was missing, so `make bundles` installed the test
packages too (Xvfb, which brings X and xauth; the Playwright browsers and their system packages;
tauri-driver). Now `--ensure` installs only what building needs (`install build` in
scripts/setup.sh: the build's system packages, the pinned tools, the toolchain, the npm
packages) and asks "Install what building needs now? [Y/n]"; `make setup` still installs
everything. Turned down: leaving it as it was (a packager's machine gets an X server it never
uses). Test: scripts/setup.test.sh (`--ensure` installs no xvfb; `make setup` does).
