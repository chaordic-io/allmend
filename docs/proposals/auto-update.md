---
title: Auto-update of the desktop app
status: building
date: 2026-12-11
area: [ux, release]
decisions: [2026-12-11-the-desktop-app-updates-itself-from-github-releases-after-as]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> user's call. Statements about third-party behaviour cite a source; those marked **(verify)** must
> be checked against the primary source before the step that implements them.

## Request (verbatim)

"can we do an auto-updater feature, using Tauri, that checks Githubs releases for new versions and
updates in place after prompting for update, where possible (appimage and Mac I think?). Please give
me feedback before starting." Then, on the feedback: "Make auto-update also an tickbox they can
disable in settings. I think we do it as a release 0.1.1" (product owner, 2026-12-11)

## Summary

- The desktop app asks GitHub's latest published release whether a newer version exists, 10 s after
  start and then every 24 hours while it runs, and on "Check for updates" in Settings.
- A newer version is offered in a dialog with its version and release notes: "Install and restart",
  "Later", "Skip this version". The AppImage, the macOS app and the Windows msi update in place; the
  deb and rpm are offered the release page to download from (their package manager owns the files).
- Settings → Updates: a tick box "Check for updates automatically" (on by default, kept on this
  device), "Check now", and what the last check found. Off means the app never contacts GitHub on
  its own.
- Updates are signed with an update key of the product owner's (Tauri's minisign signatures),
  separate from Apple and Windows code signing; the app refuses an unsigned, wrongly signed or older
  update.
- Before it restarts, every open editor's text is saved (as closing the window does) and every vault
  is stopped (its watcher and lease); an edit that can't be saved stops the update.
- release.yml builds the update files with the key from the repository's secrets and attaches a
  `latest.json` to the release; drafts and pre-releases are never offered.
- Ships in 0.1.1; 0.1.0 is released without it (its users download 0.1.1 once by hand).
- About 1–1.5 days, in the steps of §6.

## Assumptions

None open: the owner accepted the recommendations of the feedback (§Q-a), with the tick box and
0.1.1 as their changes.

## Purpose fit

The product is offline-first and self-hosted (SPEC §0); an update check is the first connection the
desktop app makes on its own to a server the user did not set up. That is why it is a visible
setting the user can turn off, why it sends nothing but the request for `latest.json` (no
identifiers, no vault data), and why a manual check stays when it is off. Updates in place serve
"installs and starts everywhere" (docs/proposals/starts-everywhere.md) after the first install.

## 1. Current state

- docs/spec/06-ux.md "Desktop specifics" already asks for "Auto-update on all three"; nothing built.
- release.yml builds deb, rpm, AppImage (Ubuntu 22.04), app + dmg (macOS, ad-hoc signed), msi
  (Windows, unsigned) and drafts a GitHub Release on a `v*` tag (R-3.6.138, decision
  2026-12-11-a-version-tag-drafts-a-github-release-with-every-download).
- Closing the window saves every open editor first (`saveOpenEditors`,
  app/src/shell/editor/openEditor.ts); `Vaults` stops each vault on drop (app/src-tauri/src/core.rs).
- Device settings live in the webview's local storage (app/src/platform/deviceSettings.ts).

## 2. Requirements and sources

- tauri-plugin-updater 2.14.1 (Apache-2.0 OR MIT): `check()` reads a static JSON
  (`version`, `notes`, `pub_date`, `platforms.<os>-<arch>[-<bundle>]` with `url` and `signature`),
  compares with the running version (newer only), downloads, verifies the minisign signature
  against the configured public key, installs: AppImage replaced in place; macOS `.app.tar.gz`
  unpacked over the app; Windows msi run by msiexec (the app exits); deb/rpm installed through
  pkexec/sudo (source read 2026-12-11, `src/updater.rs`). It learns which bundle it runs from
  (`bundle_type()`) from a marker the bundler writes into the program.
- `bundle.createUpdaterArtifacts: true` makes the bundler sign the AppImage, the msi and a
  `.app.tar.gz` (each with a `.sig`); it needs `TAURI_SIGNING_PRIVATE_KEY` (and its password)
  **(verify in the first release run)**.
- GitHub serves `/<repo>/releases/latest/download/<asset>` from the latest release that is neither a
  draft nor a pre-release.

## 3. Design

### 3.1 Shell (app/src-tauri/src/update.rs) *(convention)*

- Commands `update_check { manual }`, `update_download`, `update_install`. The check returns the
  offer (`version`, `notes`, `date`, `inPlace`: whether this bundle updates in place) or none.
  The download fetches and verifies the update and keeps it in memory; the install installs, then
  stops every vault and restarts, so a failed install leaves the vaults running (Windows: the
  vaults are stopped just before the msi's installer takes over and restarts the app).
- A build that isn't a bundle (development, the e2e build) has nothing to update: the check
  answers none and the UI says updates come with installed builds.
- The deb and rpm check the AppImage's entry (`linux-x86_64`) for the version only; the dialog then
  opens the release page instead of installing (the owner accepted "prompt only" for them).
- The endpoint and the public key are in tauri.conf.json (`plugins.updater`); tests build the
  updater with their own endpoint and key, against a real HTTP server.
- Logging (E9): a check that can't reach GitHub is expected (offline): `info`, said in Settings,
  never an error. A refused signature is a real failure: one `error`, the update discarded.

### 3.2 UI

- Settings → Updates (desktop only): the tick box, "Check now", the last result ("Allmend 0.1.1 is
  up to date", "Allmend 0.1.2 is available", "Couldn't check: …").
- The automatic check honours the tick box (device setting `allmend.updates.auto`, default on) and
  "Skip this version" (`allmend.updates.skip`); "Check now" ignores the skip.
- The dialog: the version, the release notes as plain text (no markdown parsed outside vault-core),
  a link to the release page, the three buttons; while downloading, the progress; then "Restarting…".
  "Install and restart" saves every open editor first; if one can't be saved, the update stops and
  the editor says why (E13).

### 3.3 Release

- release.yml's desktop job builds without the key and makes the Mac app's `.app.tar.gz` with
  `tar`; a `sign` job (version tags only, GitHub Environment `release`) is the only one given the
  secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` and signs the three
  update files (decision 2026-12-11-the-update-key-is-given-to-one-signing-job-in-a-tag-only-env);
  `make bundles` and check.yml build without it (no key there).
- The publish job writes `latest.json` from the downloads (app/scripts/updateManifest.ts, tested):
  `linux-x86_64` and `linux-x86_64-appimage` (AppImage), `darwin-aarch64` and
  `darwin-aarch64-app` (`.app.tar.gz`), `windows-x86_64` and `windows-x86_64-msi` (msi); notes
  from docs/release-notes/<version>.md. The job refuses to draft a release missing any of them.
- The update key: generated once; the private half and its password go into the repository's
  secrets and a backup the owner keeps (losing it means installed apps can never update again);
  the public half is in tauri.conf.json.

## 4. Options considered

- **The JS updater plugin in the webview**: needs updater and process permissions in the webview's
  capabilities; turned down, the shell keeps such powers in Rust (as the folder picker and the
  hotkey).
- **Installing deb/rpm through pkexec** (the plugin can): turned down for now, the owner accepted
  "prompt only"; an admin-password prompt from the app and a terminal `sudo` fallback without a
  terminal are a worse experience than the release page. Revisit with an apt/dnf repository.
- **Checking only on request**: turned down by the owner's answer (automatic, with a tick box).

## 5. Tests and verification

- Rust, against a real HTTP server on 127.0.0.1 with a test key (its public half and signatures of
  fixed payloads committed; the private half never): a newer version is offered, the same or an
  older one is not, a bad signature is refused and leaves the program as it was, an AppImage
  install replaces the file named as the program, an offline endpoint is "couldn't check" with no
  error log.
- vitest: the settings section, the tick box kept on the device, the skip, the dialog's flow
  (save first, a failed save stops it, progress, a deb/rpm offer opens the page), the platform
  bridge's decoding.
- updateManifest.ts: every platform present, a missing one refused, signatures read from the
  `.sig` files, URLs at the tag.
- i18n completeness over 12 catalogues; the release run checked when 0.1.1 is tagged.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Proposal, decision, spec | 1 h |
| 2 | Shell: updater module, commands, tests against a real server | 3 h |
| 3 | UI: Settings → Updates, the dialog, the schedule, 12 catalogues, tests | 3 h |
| 4 | release.yml + updateManifest.ts with tests; the key (owner: secrets) | 2 h |
| 5 | Verified point: review loop, gate, e2e, smoke, bundles | 2 h |
| 6 | 0.1.1: version bump, release notes; owner tags | 0.5 h |

## Q. Questions for the user

1. **When does it check?** (a) at start and daily, with "Check now" and a setting to turn the
   automatic check off *(recommended)*, (b) only on request.
2. **The prompt:** (a) version, notes, Install and restart / Later / Skip this version
   *(recommended)*, (b) Install / Later.
3. **Save and stop the vaults before the restart:** (a) always; an edit that can't be saved stops
   the update *(recommended)*.
4. **Which releases:** (a) published stable releases only *(recommended)*, (b) a beta channel too.
5. **In 0.1.0?** (a) yes, hold the draft, (b) no, in 0.1.1.
6. **deb/rpm:** (a) offer the release page *(recommended)*, (b) install through the plugin.

## Q-a. Answers

Product owner, 2026-12-11: "Make auto-update also an tickbox they can disable in settings. I think
we do it as a release 0.1.1", in reply to the feedback that recommended 1(a), 2(a), 3(a), 4(a), 6(a)
and asked to go ahead with them: 1 (a) with the tick box in Settings, 2 (a), 3 (a), 4 (a), 5 (b),
6 (a).

## Built

Conventions taken during the build (technical, reversible):

- The shell's three commands (`update_check`, `update_download`, `update_install`) hold the offered
  and the downloaded update in managed state; the UI names the version it means, and a version
  that isn't the one held is `conflict`. Download progress goes over a Tauri channel, every 512 KiB.
- `requireSignedVersion` is on (tauri.conf.json): release.yml signs each update again with
  `tauri signer sign --app-version`, as the bundler's own signature carries no version, and
  `updateManifest.ts` refuses a signature bound to another version.
- `latest.json` is written in the publish job from the flattened downloads (Node from mise, as the
  other jobs); its URLs are `releases/download/<tag>/<file>`, so they work once the draft is
  published.
- Tests use a test key whose public half and signatures of fixed payloads are committed
  (app/src-tauri/tests/fixtures/update); its private half was never written to the repository.
- The release update key was generated 2026-12-11 into the git-ignored `allmend-private/update-key/`
  (key, password, public half); the owner adds the two secrets and keeps a backup.
