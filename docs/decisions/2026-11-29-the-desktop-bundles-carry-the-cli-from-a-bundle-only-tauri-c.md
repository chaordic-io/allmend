---
title: The desktop bundles carry the CLI from a bundle-only Tauri config
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [desktop, agents]      # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.74]             # the docs/SPEC.md section(s)
tests: [app/scripts/sidecar.test.ts, app/src-tauri/src/cli_copy.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/agents-in-the-app.md §3.1, step 1: the desktop app ships the `allmend` CLI as a
Tauri sidecar (`bundle.externalBin`). tauri-build checks and copies every `externalBin` file in
the app crate's build script, so naming it in `tauri.conf.json` would make every `cargo build`,
`clippy` and test run of the shell fail until the release CLI had been built first.

## Decision

- `app/src-tauri/tauri.bundle.json` holds `bundle.externalBin: ["binaries/allmend"]` and a
  `beforeBuildCommand` that also runs `app/scripts/sidecar.ts`, which builds `allmend` (release,
  or debug for a debug bundle; `--target` only for another target than the host's) and copies it
  to `src-tauri/binaries/allmend-<triple>[.exe]` (git-ignored).
- Every bundle build passes it (`tauri build --bundles … --config src-tauri/tauri.bundle.json`:
  `make bundles`, release.yml); a test reads both and fails on a bundle build without it.
  Unbundled builds (`make app-build`, the e2e builds, cargo) carry no CLI and build none.
- The app copies the bundled CLI to a stable per-user folder at each start when its bytes differ
  (R-3.6.74), from beside its own program, where Tauri puts sidecars.
- Release builds also make static musl CLIs on native x86_64 and arm64 runners (no cross
  toolchain; `musl-tools` for aws-lc-sys's C), checked to be static, with SHA-256 sums.

## Alternatives turned down

- `externalBin` in `tauri.conf.json` with a placeholder file when the CLI isn't built: a bundle
  could ship the placeholder.
- Building the CLI inside the shell's build script: a nested cargo build of the workspace.
- The desktop program doubling as the CLI (the proposal's §4): links the webview, and a
  GUI-subsystem program on Windows has no usable stdio for MCP.

## Conventions taken during the build

- The sidecar is named `allmend`, so the deb and rpm install it as `/usr/bin/allmend`; the
  build script's copy to `target/<profile>/allmend` replaces the CLI built there with the same
  bytes.
- The app copies only when its compiled config names `binaries/allmend` in
  `bundle.externalBin`, which only a bundle build merges in (Tauri passes the merged config to
  the build as `TAURI_CONFIG`): an unbundled build (`tauri dev`, the e2e builds) finds the
  workspace's debug `allmend` beside it in `target/` and must not replace the per-user copy or
  `allmend-app.path` with it (review finding app-shell#1).
- The copy compares the files' bytes (size first) rather than a version: a development build
  keeps its version number across changes.
