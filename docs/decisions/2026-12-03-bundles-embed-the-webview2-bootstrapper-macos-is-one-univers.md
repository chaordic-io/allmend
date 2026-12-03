---
title: Bundles embed the WebView2 bootstrapper, macOS is one universal app, every bundle is start-tested on clean images, and the shell says why it couldn't start
date: 2026-12-03
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [infra, ux]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.137, R-3.6.138, R-3.6.139]
tests: [app/scripts/startsEverywhere.test.ts, app/scripts/sidecar.test.ts, scripts/bundle-smoke.test.sh, app/src-tauri/src/start.rs, app/src-tauri/tests/start_failure.rs, app/src/i18n/catalogues.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/starts-everywhere.md, accepted 2026-12-03 (see the product decision
2026-12-03-macos-builds-are-signed-ad-hoc-and-windows-stays-unsigned-fo.md), build steps 1–5. Its
conventions, and the technical choices the build made.

## Decision

- **Windows:** `webviewInstallMode: embedBootstrapper` (+1.8 MB): the install no longer depends on
  downloading the bootstrapper first; it still needs a connection when WebView2 is missing.
- **macOS:** one universal app (`--target universal-apple-darwin`), one download for Apple silicon
  and Intel. The bundled CLI is built for both architectures and joined with `lipo`
  (app/scripts/sidecar.ts), since `externalBin` takes one file named for the bundle's triple.
  release.yml checks `codesign --verify --deep --strict`, that the signature is ad hoc, and both
  architectures in every program in the app.
- **Linux release base:** the release job runs on `ubuntu-22.04` with the same apt list as before
  (every package exists in jammy: checked 2026-12-03).
- **Start checks (R-3.6.138):** `make bundle-smoke` runs each Linux bundle in fresh containers of
  digest-pinned images (Ubuntu 22.04, 24.04, Debian 12, Fedora 45, Arch), copying files in with
  `docker cp` (bind mounts don't reach a rootless Podman host from a container). The app runs as a
  normal user. Whether a run is expected is decided by glibc: the image's against the build
  machine's (`BUILD_GLIBC`, default this machine's); unexpected runs are shown, not hidden. The
  AppImage runs get a desktop baseline first (GTK 3, Mesa incl. GLES, ALSA): found by running it
  on a clean Debian 12, which lacked libfribidi, libasound and libGLESv2, all on AppImage's exclude
  list of libraries every desktop has. The macOS and Windows checks run on the release runners
  after the build, before the upload.
- **The "couldn't start" message (R-3.6.139):** the shell creates its main window itself
  (`create: false` in tauri.conf.json), because Tauri creates configured windows inside its event
  loop's setup and panics (`Failed to setup app`) when one fails, so nothing could be said. On
  failure the message box is shown from a worker thread with rfd (already in the build through
  tauri-plugin-dialog) while the main thread keeps the event loop running, which the box needs
  (blocking the main thread inside setup would wait on itself on Linux, where rfd runs GTK on its
  own thread), then the app exits with code 1. The messages are `startFailure.*` keys in the UI's
  catalogues, so they get the catalogue checks (all twelve locales, ICU, de-CH without ß, French
  spacing); build.rs copies them into the shell. The locale comes from the system's preferred
  languages (`sys-locale`, a new dependency without dependencies of its own on desktop, MIT OR
  Apache-2.0) matched as the UI matches them, a second copy of a 20-line rule kept equal by the
  UI's own test cases. tauri-runtime becomes a direct dependency (same version, already in the
  build) to name the window and web view errors.
- **The test of the message:** the native box can't be reached by WebDriver, so the integration
  test runs the debug program with `ALLMEND_DEBUG_FAIL_START` on its own Xvfb with `-fbdir` and a
  black root, and sees the box as the first lit pixels on the screen (no window manager, and the
  main window is never created on this path), the program still waiting for an answer, one error
  line with the cause and the system's locale, and no vault made.

## Alternatives turned down

- `offlineInstaller` (+127 MB) or a fixed WebView2 runtime (+180 MB): WebView2 is part of Windows
  10 and 11; the size buys little.
- Two macOS downloads (one per architecture): one universal app is simpler for people.
- A panic hook or `catch_unwind` around Tauri's own window creation: the panic happens inside the
  platform's event loop callback, where unwinding aborts on Linux; creating the window ourselves
  gives an ordinary `Result`.
- A Rust-only catalogue for the message: it would miss the catalogue checks the UI's have.
- Including all twelve UI catalogues in the program (about 1.1 MB) to read six keys: build.rs
  extracts only them.
- Testing the AppImage on bare container images: they lack what every desktop has, so the
  failures would say nothing about people's machines.

## Conventions taken during the build

- Buttons "Open help page" and "Close"; the message box is an error box.
- The help link is the page on GitHub (`main` branch).
- The smoke runs sequentially, one fresh container per bundle and image (about 10 minutes here).
