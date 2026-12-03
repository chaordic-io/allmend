---
title: Bundles carry third-party notices made with cargo-about
date: 2026-12-03
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [release, licences]    # one or two of the spec's areas, e.g. invoicing
spec: ["3.6", "5"]           # the docs/SPEC.md section(s)
tests: [app/scripts/notices.test.ts, app/src/shell/views/AboutSection.test.tsx, app/src-tauri/src/notices.rs, app/src-tauri/src/menu.rs, "make notices-check"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/publishing-pass.md Q9 and Q11: the desktop bundles ship hundreds of MIT, BSD,
Apache-2.0 and other dependencies whose licences require their notices to travel with the
binary, and the app showed no licence line (AGPL-3.0 §5(d), "Appropriate Legal Notices"). The
recommended answers were Q9 (a) "add 'Allmend is free software under the GNU AGPL 3.0 or later'
with a source link to Settings and the About box, translated into the 12 locales, before the
release" and Q11 (a) "generate a `THIRD-PARTY-NOTICES` file at bundle time (cargo-about for the
Rust tree, a script over the npm lockfiles), ship it in every bundle and link it from the About
box". The product owner answered the open list with "your recommendation on all." (2026-12-03).

## Decision

- **A new tool, cargo-about 0.9.3** (EmbarkStudios, MIT OR Apache-2.0; released 2026-10-26),
  pinned in `mise.toml` (`github:EmbarkStudios/cargo-about`) with the release's SHA-256 for
  linux-x64, macos-arm64 and windows-x64 in `mise.lock` (checked against the `.sha256` files
  published with the release). A build tool, never linked into the product. `make setup` installs
  it with the other mise tools; `scripts/setup.sh` lists it among what building needs.
- **`about.toml`** (repository root): `accepted` is exactly deny.toml's allow list
  (`app/scripts/notices.test.ts` keeps them equal), so cargo-about reproduces only licences the
  licence gate already allows, and fails (`--fail`) on a crate none covers; `targets` are the
  bundles' platforms; dev-dependencies and the workspace's own crates (private) left out; build
  scripts and proc macros kept.
- **`app/scripts/notices.ts`** writes `THIRD-PARTY-NOTICES.txt` (a `.txt`, so every system opens
  it in its text app): cargo-about's JSON for the app's (`app/src-tauri`) and the CLI's
  (`crates/vault-cli`) dependency trees on the bundles' platforms, and for the WebAssembly modules
  the app's web build embeds (`crates/vault-wasm`, `crates/pdf-wasm`: vite.config.ts aliases
  `@vault-wasm`, `@pdf-wasm`; their crates are compiled into the `.wasm` every bundle carries) on
  wasm32 (`--target` per program, added after review: they were first left out), run offline after `cargo fetch --locked` so no licence is
  fetched from a crate's repository at build time (E6); then the production packages of
  `app/package-lock.json` and `crates/vault-wasm/js/package-lock.json`, each with the licence
  files it ships, leaving out packages for another OS or CPU (native Node add-ons) and those
  `licences.ts` marks `ships: false` (elkjs, stubbed out by vite.config.ts). The text is rendered
  by the script itself (no handlebars template). Before writing it checks that every crate
  `cargo tree -e normal,build` resolves for those programs on their targets, and every shipped
  package, is listed; one missing fails the build.
- **Generated at bundle time** through `tauri.bundle.json` (`beforeBuildCommand` after the sidecar
  CLI), which `make bundles` and every release.yml bundle use, and carried as a resource
  (`bundle.resources`). `make notices-check` runs the same generation and check in the gate
  without writing. The written file is git-ignored (`app/src-tauri/notices/`).
- **Linked** from Settings → About ("Third-party licenses": a shell command opens the resource in
  the system's text app through the attachments' opener) and named in the macOS About box's
  credits (SPEC R-3.6.145).

## Alternatives turned down

- **cargo-license or `cargo metadata` and a script of our own** for the Rust side: they give
  licence ids, not the texts with each crate's copyright lines, which are what the licences ask
  to be reproduced; cargo-about finds and matches the crates' licence files.
- **cargo-bundle-licenses**: less used, and no way to restrict the licences to deny.toml's list.
- **A handlebars template** (cargo-about's usual output): one more file in another language; the
  JSON is rendered in the same script that adds the npm side and checks completeness.
- **cargo-about online** (its default): it fetches licence files from crates' repositories when a
  crate's package lacks them, so the output would depend on the network at build time.
- **license-checker or another npm tool** for the JS side: a new dependency for what the lockfile
  and the installed packages' licence files already give (E6).
- **Showing the notices in an in-app dialog** (an asset in the web build): the 0.8 MB text would
  sit in every web bundle too, and the desktop opens text files well; a later change if wanted.
- **A notices file committed to the repository**: it would drift from Cargo.lock and the npm
  lockfiles between bundles.

## Conventions taken during the build

- The file's name is `THIRD-PARTY-NOTICES.txt` (the proposal said `THIRD-PARTY-NOTICES`): the
  extension lets Windows and Linux open it with a click.
- The web build shows the licence line and the source link but no notices button: it is not
  handed out as a bundle today.
- The Settings section is titled with the catalogue's existing "About Allmend" (`menu.about`), the
  macOS menu's words, and the About box's third line points to it by that name.
