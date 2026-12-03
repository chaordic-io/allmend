---
title: The desktop app starts on every supported machine, first time
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-03
area: [infra, ux]
decisions: [2026-12-03-macos-builds-are-signed-ad-hoc-and-windows-stays-unsigned-fo, 2026-12-03-bundles-embed-the-webview2-bootstrapper-macos-is-one-univers]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> owner's call. Statements about third-party behaviour cite a source; those marked **(verify)** are
> checked against the primary source before the step that implements them. The spec and
> `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"…for an already bundled app, how do we ensure that we either bundle everything needed, or somehow,
make it one click or as close as possible, for users to get what they need? An app that won't
start (even bypassing Apple security), is going to frustrate people." (product owner, 2026-12-03)

## Summary

- **Bundle everything we can, and let the system's installer fetch the rest.** That covers the
  app, the `allmend` CLI and the PDF helper (already bundled), plus the web view: the AppImage
  carries WebKitGTK, the deb and rpm declare it as a dependency, macOS has WebKit built in, and on
  Windows WebView2 comes with the system (the installer fetches it when it is missing).
- **macOS is the real risk.** An unsigned download on Apple Silicon can come up as "damaged",
  and there is no "Open anyway" for that. The minimum fix is ad-hoc signing, which is free. The
  real fix is a Developer ID with notarization, which costs USD 99 a year (§Q1).
- **Windows:** unsigned installers get a SmartScreen "unknown publisher" warning. Code signing is
  §Q2.
- **Linux:** an AppImage only runs on systems at least as new as the one it was built on (glibc).
  Releases are built on the oldest system we support (§Q3).
- **A new gate, "starts on a clean machine":** each bundle is installed on clean images (Linux
  distributions in containers; the macOS and Windows CI runners) and must start and create a
  vault. This is the check the AppImage already passes here, run everywhere.
- **When it can't start, it says why.** If the web view fails, the native side shows a native
  dialog with the cause and a link to the help page, instead of exiting silently.
- **Effort:** about 1.5 days, plus the owner's accounts for signing.

## Assumptions

1. The first release supports Linux x86_64 (deb, rpm, AppImage), macOS on Apple Silicon and
   Intel, and Windows 10 and 11 on x86_64, as `release.yml` builds today. The real question is §Q3.

## Purpose fit

SPEC §0: the desktop app is the MVP. An app that doesn't start loses the person before they see
anything. No non-goal is touched.

## 1. Current state

- `release.yml` builds unsigned bundles on `ubuntu-24.04` (deb, rpm, AppImage), `macos-15` (app,
  dmg) and `windows-2025` (msi). The decision is
  docs/decisions/2026-11-25-proprietary-for-now-unsigned-builds-in-phase-1.md.
- `app/src-tauri/tauri.conf.json`: no `macOS.signingIdentity`, no `windows.webviewInstallMode`
  (default `downloadBootstrapper`), no `minimumSystemVersion`.
- The deb built here declares `Depends: libwebkit2gtk-4.1-0, libgtk-3-0`. `apt install ./x.deb` or
  a software centre installs these; `dpkg -i` doesn't.
- The AppImage starts on an empty folder: checked on Debian 12 (glibc 2.36) at every verified
  point, and on a fresh Arch image on 2026-12-03. CI builds on Ubuntu 24.04 (glibc 2.39), so a CI
  AppImage would not run on Debian 12 or Ubuntu 22.04 **(verify)**.
- macOS and Windows bundles have never been started on a clean machine.

## 2. Requirements and sources

- macOS: on Apple Silicon "code-signing is required for all apps from the Internet". Ad-hoc
  signing (`"signingIdentity": "-"`) still needs the person to allow the app in Privacy &
  Security. Notarization needs a paid Apple Developer account, USD 99 a year
  (https://v2.tauri.app/distribute/sign/macos/, read 2026-12-03).
- Windows: "On Windows 10 (April 2018 release or later) and Windows 11, the WebView2 runtime is
  distributed as part of the operating system". The modes are `downloadBootstrapper` (default),
  `embedBootstrapper` (+1.8 MB), `offlineInstaller` (+127 MB) and `fixedVersion` (+180 MB)
  (https://v2.tauri.app/distribute/windows-installer/, read 2026-12-03).
- Windows signing options and prices (an OV certificate or Microsoft's Trusted Signing) **(verify)**.
- glibc forward compatibility: a binary built against a newer glibc fails on an older one **(verify)**.

## 3. Design

1. **macOS:** sign every build ad-hoc *(convention: free, and it changes "damaged" to "allow in
   Privacy & Security")*. With §Q1 (a), sign with a Developer ID and notarize in `release.yml`
   (secrets in GitHub, never in the repository). Build both architectures, or one universal
   build *(convention: universal, one download)*.
2. **Windows:** `webviewInstallMode: embedBootstrapper` *(convention: +1.8 MB, and the install
   no longer depends on downloading the bootstrapper)*; signing per §Q2.
3. **Linux:** build releases on the oldest supported base (§Q3). deb and rpm declare their
   dependencies (checked by the gate). The download page says `sudo apt install ./Allmend….deb`
   (or the software centre), not `dpkg -i`. For Arch, the AppImage now, an AUR package later
   (§Q4).
4. **The "starts on a clean machine" gate** (`make bundle-smoke`, and a `release.yml` job per OS):
   - Linux: install the deb on clean Ubuntu (oldest supported and current) and Debian, the rpm on
     Fedora, and the AppImage on each of these plus Arch. Start each under Xvfb on an empty
     folder: exit 124 plus `.allmend`, `AGENTS.md`, `Inbox.md` and `views` is a pass, the same
     check as today.
   - macOS and Windows: on the CI runner, install the dmg or msi, start the app on an empty
     folder and check the same files. On macOS, also check the signature and the Gatekeeper
     assessment (`codesign --verify`, `spctl --assess`) once it is signed.
5. **A failure says why.** If the web view or the window can't be created, the Rust side shows a
   native message box. It names the cause in one sentence, in the person's language (12 locales),
   and links to the help page, plus a log line through the error report path. The Linux case where
   a missing system library stops the program before it runs can't be caught in the app; packaging
   and step 4 cover it.
6. **Help page:** "If Allmend doesn't start", per OS: the exact steps, and what each warning
   means.

## 4. Options considered

- **Bundle the whole web view on every OS** (fixed WebView2, a Chromium-based shell): about 180 MB
  more on Windows, and a different engine on Linux and macOS (Electron). Turned down: the system
  web views are already present or declared.
- **A Flatpak (Flathub) instead of an AppImage:** sandboxed, with automatic updates, and its
  runtime brings WebKitGTK. But a review process, and the sandbox gets in the way of a vault in any
  folder and of the agent CLIs. Kept as §Q4 (c).
- **Asking people to run `xattr -cr` on macOS:** works, but it is exactly the frustration the
  owner names.

## 5. Tests and verification

- The gate in §3.4, on every release and weekly.
- A unit test that the failure dialog's text exists in all 12 catalogues, and an e2e test that
  forces a web view failure (an environment variable in debug builds only) and sees the dialog.
- `release.yml` fails when a macOS build is unsigned (once §Q1 is answered) or a deb declares no
  dependencies.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | macOS ad-hoc signing, universal build; Windows `embedBootstrapper`; Linux release base per §Q3 | 2 h |
| 2 | `make bundle-smoke`: Linux distribution containers (deb, rpm, AppImage) | 3 h |
| 3 | CI start test on the macOS and Windows runners | 3 h |
| 4 | Native failure dialog, 12 locales, error report, tests | 2 h |
| 5 | Help page "If Allmend doesn't start", download-page wording | 1 h |
| 6 | Developer ID signing and notarization, Windows signing (after §Q1, §Q2, with the owner's accounts) | 2 h |

## Q. Questions for the user

1. **macOS signing.** (a) *(recommended)* Join the Apple Developer Program (USD 99 a year) and
   notarize every release: the app opens with a normal double-click. (b) Ad-hoc only: free, but
   people have to allow the app in Privacy & Security once. (c) Ad-hoc now, (a) before a public
   announcement.
2. **Windows signing.** (a) *(recommended)* Microsoft's Trusted Signing (a monthly fee;
   eligibility and price to verify). (b) An OV code-signing certificate (yearly; SmartScreen
   reputation still builds up over time). (c) Unsigned for the first release, with the help page
   explaining "More info → Run anyway".
3. **Oldest Linux supported.** (a) *(recommended)* Ubuntu 22.04 and Debian 12 or newer (build on
   22.04). (b) Only current releases (build on 24.04, as now). (c) Older (20.04): more build work.
4. **Arch and other distributions.** (a) *(recommended)* The AppImage for the first release; an
   AUR package after it. (b) AUR from the first release. (c) Also Flathub.

## Q-a. Answers

- "Agree with your suggestions" on §Q3 (a) and §Q4 (a), then: "Lets do as you recommend. Ad-hoc
  signing without Apple Developer Program or Microsoft Trusted Signing for now." (product owner,
  2026-12-03). So §Q1 is (c): ad-hoc signing now, notarization later. §Q2 is (c): Windows unsigned
  for now, with the help page explaining "More info → Run anyway". Build step 6 waits.

## Built

Steps 1–5 (2026-12-03); step 6 waits for the owner's accounts (§Q-a). Spec R-3.6.137 to R-3.6.140.
Unverified until CI runs release.yml: the universal macOS build and its signature check, and the
start checks on the macOS and Windows runners.

<!-- Conventions taken during the build, so they can be revisited. -->
- **§1 verified:** CI's old base (Ubuntu 24.04, glibc 2.39) is newer than Ubuntu 22.04 (2.35) and
  Debian 12 (2.36). The AppImage built here on Debian 12 does not start on Ubuntu 22.04, though not
  for glibc: its bundled Pango needs a newer HarfBuzz than 22.04's (a library AppImage leaves to the
  system), the same build-on-the-oldest-base problem; the deb built here does start there. The
  smoke shows both as "not expected" for a local build. Every apt package of the build exists in
  Ubuntu 22.04.
- **The AppImage needs a desktop:** on a bare Debian 12 image it lacked libfribidi, libasound and
  libGLESv2 (AppImage's exclude list leaves them to the system). The smoke gives the AppImage runs
  GTK 3, Mesa (with GLES) and ALSA first, as every desktop has; the deb and rpm runs get only their
  own dependencies. The help page says the AppImage takes these from the desktop.
- **The main window is created by the shell** (`create: false`): Tauri panics when a configured
  window fails in its own setup, so nothing could be said otherwise.
- **The message box** is shown from a worker thread while the event loop runs, then the app exits
  with code 1. Buttons "Open help page" and "Close". The language is the system's, not the in-app
  setting (assumed, R-3.6.139). The help page is on GitHub, in English (assumed, R-3.6.140).
- **The message's test** sees the box on an Xvfb framebuffer (`-fbdir`): a native box can't be
  reached through WebDriver.
- **The deb and rpm declare WebKitGTK** (checked in each smoke run before the install).
- **The macOS start check** copies the app out of the mounted dmg and starts its program with a
  fresh `HOME`; the Windows one installs the msi with `msiexec /qn` on a runner that has no config
  folder for the app yet. Gatekeeper's `spctl --assess` is not checked: it passes only with a
  Developer ID and notarization (step 6).
- No download page exists; the download wording is in the release notes and the README.
