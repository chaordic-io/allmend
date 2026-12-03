---
title: Publishing pass — licence, notices, history scan, the CLI token out of the vault, 0.1.0 prepared
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-02
area: [release, security]
decisions:
  - 2026-12-02-the-agpl-is-applied-through-spdx-lines-a-notice-and-a-gate-c.md
  - 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-.md
  - 2026-12-03-the-publishing-pass-s-assumed-answers-are-confirmed-holder-s.md
  - 2026-12-03-bundles-carry-third-party-notices-made-with-cargo-about.md
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> owner's call; they were built on their recommended answer, marked as assumed until the owner
> confirmed them on 2026-12-03 (§Q-a), each so that another answer is a one-line change. Statements about licences cite a
> source; those marked **(verify)** must be checked against the primary source before the release.
> This is not legal advice: the CLA text and a lawyer's review of it
> are the owner's, later (decision 2026-11-28-client-and-sync-server-are-agpl-3-0-…).

## Request (verbatim)

Queue row 12 (.agents/work/main.md): "Publishing pass: history scan, LICENSE AGPL-3.0-or-later +
headers + crate metadata, licence checks, trademark notice, CONTRIBUTING, README final pitch
(decision 2026-11-30-the-pitch-…), release notes, CLI token out of the vault, crate rename decision
→ prepare 0.1.0 locally, final test build". The decision 2026-11-28-client-and-sync-server-are-agpl-3-0-…
lists the pass's contents; STATUS.md "Before the first release" repeats them; decision
2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va (2) puts the CLI token's move
into this pass.

## Summary

- **History scan** with gitleaks 8.30.1 and trufflehog 3.100.1 (pinned, through mise, outside the
  repo) and a grep scan for personal data over every object reachable from any ref. Findings are
  reported (§1.1); history is never rewritten here (a rewrite needs the owner's force-push).
- **Licence files:** `LICENSE` (the AGPL-3.0 text, verbatim from gnu.org), `NOTICE` (copyright
  holder, licence, trademark pointer), `TRADEMARKS.md`.
- **SPDX headers** (`SPDX-License-Identifier: AGPL-3.0-or-later`) on every source file (Rust,
  TS/TSX/JS, CSS, shell), with a gate check `make licence-check` that also pins the crate and
  package metadata and the version agreement.
- **Metadata:** every crate `license = "AGPL-3.0-or-later"`, `authors`, `repository`,
  `publish = false` (already so); `app/package.json` and the vault-wasm JS package licensed the same;
  Tauri's bundle `copyright` and `license` (the macOS About box and the deb/rpm metadata).
- **Licence checks:** deny.toml's allow list re-checked against GPLv3/AGPLv3 compatibility (§2);
  its policy text changes from "proprietary, permissive only" to "AGPL-compatible only".
- **The CLI's device token leaves the vault folder** (R-3.3.61, R-3.3.63): the keychain, else an
  owner-only file in the user's config folder, never `.allmend/local/credentials`; a token found
  there from an earlier version is deleted unread on first use, never imported (revised after the
  review loop: agents can plant one; decision 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-).
- **Docs:** CONTRIBUTING.md (CLA required, linked before contributions are accepted; dev setup; the
  gate; the review loop), README final pitch per decision 2026-11-30-the-pitch-…, every claim
  checked against the code, release notes `docs/release-notes/0.1.0.md`, `CHANGELOG.md`.
- **0.1.0 prepared locally:** versions agree across Cargo, npm and Tauri (checked by the gate); no
  tag, no push.
- **Effort:** about 7 h, as queued.

## Assumptions

Each is §Q's recommended answer, built; all confirmed by the product owner on 2026-12-03 (§Q-a).
See §Q for the options.

- Copyright holder: Wille Faler (Q1).
- Per-file headers: the SPDX line only (Q2).
- Trademark: a short TRADEMARKS.md, no claim of registration (Q3).
- Crate names kept, nothing published to crates.io (Q4).
- CONTRIBUTING says a CLA is required and will be linked (Q5).
- Repository URL `https://github.com/chaordic-io/allmend` (the `origin` remote; Q6).

## Purpose fit

Section 0's users run agents sandboxed and trust the product because the files are theirs; an
open-source licence they can read, and a token an agent in the vault cannot read, serve that trust
directly. Publishing is the precondition for the first release (decision 2026-11-30-the-first-
release-presents-the-local-app-…). No non-goal is touched.

## 1. Current state

- **Licence:** `Cargo.toml:20` `license = "LicenseRef-Proprietary"` (every crate inherits it);
  `app/package.json:6` `"license": "UNLICENSED"`; no `LICENSE`, `NOTICE`, `CONTRIBUTING.md`,
  `TRADEMARKS.md` or `CHANGELOG.md`; no SPDX header in any file. README "Licence" says the licence
  files are pending.
- **deny.toml:1-21** still describes the proprietary policy; `.github/workflows/release.yml:5` says
  "phase 1: proprietary, unsigned builds".
- **publish:** `Cargo.toml` `publish = false` in `[workspace.package]`, inherited by every crate
  (the fuzz crate has its own `publish = false`).
- **Versions:** every crate 0.1.0, `app/package.json` 0.1.0, `app/src-tauri/tauri.conf.json` 0.1.0.
- **The CLI token** is still written into the vault: `crates/vault-cli/src/remote.rs:101-107`
  (`credential_files` puts `.allmend/local/credentials` first when a vault is in scope),
  `:187-219` (`save_credentials`), `:636-645` (`clone` copies the user file's entry into the vault).
  Spec R-3.3.61 and R-3.3.63 describe that behaviour. Not built yet.
- **README** already carries the decided one-liner and the release split (decisions 2026-11-30-…).

### 1.1 History scan (2026-12-02)

Scope: every object reachable from any ref (`--all`: `main`, `origin/main`, and 47
`refs/review/trees/*` review-loop snapshot commits), 80 commits, 32 of them on `main`.

- **gitleaks 8.30.1** (`gitleaks git --log-opts=--all`): no leaks.
- **trufflehog 3.100.1** (`trufflehog git file:///workspace`, verified and unverified): 98 hits, all
  the `Postgres` detector on the test URL `postgres://u:secret@db/x` in
  `crates/allmend-server/src/config.rs` (and its earlier path `crates/vaultd/src/config.rs`) in
  config-parsing tests: a fixture, not a credential. None verified.
- **Personal data** (a scan of every text blob for e-mail addresses, home paths, IP addresses,
  phone numbers, private keys and token prefixes):
  - The owner's name and e-mail `wfaler@chaordic.io`: author of all commits, and in
    `.agents/USER.md`, `.agents/WORKING.md`, `.agents/work/main.md` (the commit policy).
    Expected for a published repo; listed so the owner knows (Q7).
  - Every other address is `@example.com`/`.org`/`evil.example` test data; IPs are loopback,
    documentation ranges (203.0.113.x, 198.51.100.x, 192.0.2.x) or the sandbox's podman network
    (10.88.0.x in `.agents/ENVIRONMENT.md`, `deploy/smoke.sh`); home paths are fixtures
    (`/home/me`, `C:\Users\me`); `ghp_` is a token prefix in redaction tests; `+00000000042` is a
    key fixture in `crates/vault-store/src/keys.rs`. None is personal data.
  - `.agents/ENVIRONMENT.md` names the host OS history and the private clone URL; harmless.
- **Private material in history (finding):** the six review-loop snapshot commits
  13cb10f, daa64ae, 7f39c76, 7f3f236, 3b3b1a6 and 7955d60 (2026-12-01), reachable only from the
  local refs `refs/review/trees/d36a2eb…`, `90559db…`, `d5a8e12…`, `1a1ebd3…`, `369d37f…` and
  `02b6030…`, still hold the owner's private product documents that were moved out of git on
  2026-12-01 (two proposal files since deleted, and sections of two others). `main` and
  `origin/main` are clean (checked file by file). Those refs must not be pushed (Q8). Nothing was
  rewritten or deleted here.
- `.agents/work/main.md` on `main` mentions that private notes exist in a git-ignored folder
  (generically, no content); `.gitignore` names the folder. No contents leaked.
- No file over 3 MB anywhere in history (largest: `.claude/review/history.jsonl`, 2.9 MB).

## 2. Requirements and sources

- **AGPL-3.0 text:** https://www.gnu.org/licenses/agpl-3.0.txt, copied verbatim; the SPDX
  identifier `AGPL-3.0-or-later` (https://spdx.org/licenses/AGPL-3.0-or-later.html). The "or
  later" choice is decision 2026-11-28-… § Licence version.
- **How to apply:** the licence's own "How to Apply These Terms" puts a notice in each file; the
  REUSE specification 3.3 (https://reuse.software/spec-3.3/) accepts an SPDX tag per file with the
  copyright stated elsewhere (Q2).
- **Compatibility** with AGPL-3.0 (combined works must be licensable under GPLv3/AGPLv3; GPLv3 §13
  allows combining with AGPLv3): the FSF licence list,
  https://www.gnu.org/licenses/license-list.html. The allow list, item by item:
  | Licence | GPLv3-compatible per the FSF list | Note |
  |---|---|---|
  | MIT (Expat) | yes | |
  | Apache-2.0 | yes (GPLv3 only, not GPLv2) | |
  | Apache-2.0 WITH LLVM-exception | yes | the exception only removes conditions |
  | BSD-2-Clause, BSD-3-Clause | yes | |
  | ISC | yes | |
  | Zlib | yes | |
  | BSL-1.0 (Boost) | yes | |
  | CC0-1.0 | yes | as a public-domain dedication |
  | MPL-2.0 | yes, unless a file carries Exhibit B ("Incompatible With Secondary Licenses") | checked: none of the MPL crates in the lockfile (cssparser, cssparser-macros, selectors, dtoa-short, option-ext) carries Exhibit B |
  | NCSA (libfuzzer-sys only, never shipped) | yes | |
  | Unicode-3.0 | **(verify)** the FSF lists the Unicode data-files licence (Unicode-DFS-2016) as compatible; Unicode-3.0 is its successor with the same permissive terms, not yet named on the list | |
  | CDLA-Permissive-2.0 | **(verify)** not on the FSF list; permissive (attribution only), so no conflict known | webpki-root-certs data |
  | Unlicense (npm exception robust-predicates) | yes | |
  No listed licence is incompatible; the list stays as it is. GPL-family licences are not added
  until a dependency needs one (Q10).
- **Binary distribution notices:** MIT, BSD, Apache-2.0 and others require their notices to travel
  with binaries. The desktop bundles ship hundreds of such dependencies with no notices file today
  (Q11; not built here).
- **AGPL §13** (network use): a modified version that users interact with over a network must
  offer its source. Relevant to `allmend-server` and to a hosted web build; not to the local app.
  An "Appropriate Legal Notices" line (§5(d)) in the app's UI is the owner's call (Q9).

## 3. Design

### 3.1 Notices and headers *(convention unless noted)*

- `LICENSE`: the GNU text, byte for byte; the gate checks its SHA-256 so it cannot drift.
- `NOTICE`: "Allmend", `Copyright (C) 2026 <holder>` (Q1), the licence statement from the AGPL's
  "How to Apply" (or-later wording), a pointer to TRADEMARKS.md and to the dependencies' own
  licences.
- SPDX line as the first comment line (after a shebang): `// SPDX-License-Identifier:
  AGPL-3.0-or-later` in `.rs .ts .tsx .js .mjs .cjs`, `/* … */` in `.css`, `#` in `.sh`. Not in
  SQL migrations: sqlx checks each applied migration's checksum, and an edited migration fails on
  every existing database; not in JSON, markdown, HTML, snapshots or fixtures.
- `make licence-check` (in `make check`, `scripts/licence-check.sh` with its own test
  `scripts/licence-check.test.sh`, like the name check): fails on a tracked or new source file
  without the line in its first three lines; on a `LICENSE` that is not the GNU text; on a crate,
  `app/package.json` or the vault-wasm JS package whose licence is not `AGPL-3.0-or-later`; on a
  `NOTICE`, `Cargo.toml` `authors` or Tauri `copyright` that disagree on the holder; on versions
  that disagree across the crates, `app/package.json`, its lockfile and `tauri.conf.json`.

### 3.2 Metadata

- `[workspace.package]`: `license = "AGPL-3.0-or-later"`, `authors = ["Wille Faler"]` (Q1),
  `repository = "https://github.com/chaordic-io/allmend"` (Q6), `publish = false` (Q4); every crate
  inherits `authors` and `repository`.
- `app/package.json`: `"license": "AGPL-3.0-or-later"`, `"author"`, `"repository"`; the vault-wasm
  JS package the same licence. Both stay `private: true` (never published to npm).
- `tauri.conf.json` `bundle.copyright` and `bundle.license` (shown in the macOS About box through
  `app/src-tauri/src/menu.rs:361-366`, and written into the deb and rpm metadata).
- `deny.toml`'s header and the MPL-2.0 comment describe the AGPL policy;
  `.github/workflows/release.yml`'s comment drops "proprietary".

### 3.3 The CLI token out of the vault

- `save_credentials`: the keychain, else the user's credentials file, never a vault file.
- The user's file: `$XDG_CONFIG_HOME/allmend/credentials`, else `%APPDATA%\allmend\credentials`
  on Windows, else `~/.config/allmend/credentials` *(convention: Windows rarely sets HOME, and
  the vault file used to cover that case)*.
- `load_credentials`: the keychain, then the user's file.
- An old `.allmend/local/credentials` in a vault: on the first command that looks up a login in
  that vault, the file is deleted unread and stderr says so once; without a login stored outside,
  the command asks to log in once more *(revised: the first build moved its entries to the keychain
  or the user's file, which let an agent plant a token for its own account user-wide; decision
  2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-; confirmed by the
  product owner 2026-12-03, §Q-a)*.
- `clone` no longer copies the user's entry into the vault.

### 3.4 Docs

- README: the decided pitch stays; "Licence" states the licence and points to LICENSE, NOTICE and
  TRADEMARKS.md; "Contributing" points to CONTRIBUTING.md. Every claim was checked against code (§5).
- CONTRIBUTING.md: CLA required, linked before contributions are accepted (Q5); dev setup from
  ENVIRONMENT.md facts; the gate; the review loop; decisions and proposals; SPDX headers.
- TRADEMARKS.md (Q3). `docs/release-notes/0.1.0.md`; `CHANGELOG.md` with a 0.1.0 entry linking the
  notes.

## 4. Options considered

- History rewrite (filter-repo) of the private snapshots: not done here; the six refs are local
  review-loop pins the loop can recover from a matching commit, so deleting them is enough (Q8).
- A full copyright header per file: Q2 (b).
- cargo-about for third-party notices: Q11.

## 5. Tests and verification

- `scripts/licence-check.test.sh`: a missing header, a wrong licence, a changed LICENSE, a holder or
  a version that disagrees each fail; a clean tree passes.
- CLI token: a login inside a vault writes nothing under the vault (`sync_e2e`, `cli`, `claims`
  tests updated, citing decision 2026-11-29-wayland-gets-…); clone writes no vault credentials; an
  old vault file is deleted and never stored user-wide (a planted one included), and without a
  stored login the command says to log in; Windows' APPDATA
  fallback unit-tested on the path function.
- `cargo deny`, `make app-licences` with the new metadata.
- The gate in one clean run.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | This proposal; history scan (done, §1.1) | 1 h |
| 2 | LICENSE, NOTICE, TRADEMARKS.md, SPDX headers, `make licence-check` | 1.5 h |
| 3 | Crate/package/Tauri metadata; deny.toml policy text | 0.5 h |
| 4 | CLI token out of the vault: code, tests, spec, decision | 2 h |
| 5 | CONTRIBUTING, README, release notes, CHANGELOG | 1.5 h |
| 6 | 0.1.0 consistency; gate | 0.5 h |

## Q. Questions for the user

1. **Copyright holder** named in NOTICE, `Cargo.toml` `authors`, `app/package.json` `author` and
   Tauri's `copyright`. (a) *(recommended)* Wille Faler, an individual: the commit author, matching
   the CLA decision's "sole copyright holder"; (b) a company. Built on (a), confirmed 2026-12-03 (§Q-a); another answer changes one line in each of those four files (the gate checks
   they agree).
2. **Per-file headers.** (a) *(recommended)* the SPDX line only, copyright in NOTICE (REUSE
   style); (b) a full copyright and licence header per file. Built on (a) *(assumed)*.
3. **Trademark notice.** (a) *(recommended)* a short TRADEMARKS.md: the "Allmend" name and logo are
   not licensed under the AGPL; a fork that changes the code must use another name; no claim of
   registration; (b) none; (c) a fuller policy after a lawyer's review. Built on (a) *(assumed)*.
4. **Crate names** (`vault-core`, `vault-cli`, `vault-wasm`, …). (a) *(recommended)* keep them,
   `publish = false` on every crate for 0.1.0 (nothing on crates.io); rename (e.g. `allmend-core`)
   only if crates are ever published; (b) rename now. Built on (a) *(assumed)*.
5. **CONTRIBUTING and the CLA** (decided: a CLA). (a) *(recommended)* CONTRIBUTING says a CLA is
   required and will be linked before contributions are accepted; no CLA text from us; (b) also
   name a CLA service (e.g. CLA Assistant). Built on (a) *(assumed)*.
6. **Repository URL** in the metadata. (a) *(recommended)* `https://github.com/chaordic-io/allmend`
   (the `origin` remote); (b) another public home. Built on (a) *(assumed)*; one line in
   `Cargo.toml` and one in `app/package.json`.
7. **Handover and review files in the public repo** (`.agents/`, `.claude/review/` with 2.9 MB of
   review history, and the owner's e-mail in `.agents/USER.md`/`WORKING.md`). (a)
   *(recommended)* publish them: they are how the project is built and the rules in CLAUDE.md point
   to them; the e-mail is in every commit anyway; (b) remove them before publishing (a history
   rewrite to remove them from history). Nothing changed.
8. **The private snapshots in `refs/review/trees/*`** (§1.1). (a) *(recommended)* never push
   `refs/review/*` (push `main` and tags only), and delete the six named refs locally (the review
   loop recovers a lost pin from a matching commit, CLAUDE.md "Diff reviews"), then `git gc
   --prune=now` so the objects go; (b) keep them local as they are. Nothing deleted here: the owner
   runs it.
9. **A licence line in the app** (AGPL §5(d) "Appropriate Legal Notices": a fork's UI must keep
   them). (a) *(recommended)* add "Allmend is free software under the GNU AGPL 3.0 or later" with a
   source link to Settings and the About box, translated into the 12 locales, before the release;
   (b) the macOS About box's copyright only (built here) and the README. Not built: user-visible
   copy is the owner's call.
10. **GPL-family dependencies.** Now that the product is AGPL, GPLv3-family licences
    (GPL-3.0-or-later, LGPL-3.0, AGPL-3.0) would be compatible. (a) *(recommended)* add none until a
    dependency needs one, each with a decision (they would bind a future relicensing); (b) add them
    now. Nothing changed.
11. **Third-party notices in the bundles.** MIT/BSD/Apache dependencies require their notices with
    binaries; the bundles carry none. (a) *(recommended)* before the release, generate a
    `THIRD-PARTY-NOTICES` file at bundle time (cargo-about for the Rust tree, a script over the npm
    lockfiles), ship it in every bundle and link it from the About box: about 3 h and a new
    dependency (cargo-about, a decision); (b) ship without. Not built here: it is a dependency and
    bundle change that needs the slow suites.

## Q-a. Answers

- "Q12" is the old CLI token in a vault being deleted unread, never imported (app-sync §Q12 (a),
  R-3.3.61): confirmed by the owner with "open questions: as you recommend." (2026-12-03).

- "your recommendation on all." (product owner, 2026-12-03), given on the open list: Q1–Q6 and Q12
  as assumed (confirmed); Q7 (a) publish `.agents/` and `.claude/review/`; Q8 (a) never push
  `refs/review/*`, delete the six snapshot refs, then `git gc --prune=now` (the owner had backed up
  the local notes first, 2026-12-03); Q9 (a) the licence line in Settings and the About box, before
  the release; Q10 (a) no GPL-family dependency until one is needed; Q11 (a) third-party notices in
  every bundle, before the release. Also: rewrite the history to remove
  `docs/proposals/business-model.md` before the first public push (the agent's recommendation,
  2026-12-03; the owner force-pushes `main`).

## Built

2026-12-02, on the recommended answers to Q1–Q6 (assumed then; confirmed by the product owner
2026-12-03, §Q-a, decision 2026-12-03-the-publishing-pass-s-assumed-answers-are-confirmed-holder-s);
Q7–Q11 left open in that build (nothing changed for them).

- SPDX lines added to 860 source files with `scripts/licence-check.sh --fix`; `make licence-check`
  in the gate, with its own test.
- `.gitattributes` keeps `LICENSE` byte-exact (`-text`), so a Windows checkout can't change its hash.
- The fuzz crate (`crates/vault-core/fuzz`) gets `license = "AGPL-3.0-or-later"` and keeps version
  0.0.0, left out of the version check (never released).
- Tauri `bundle.licenseFile` points at `LICENSE`: to be confirmed in the owner's `make bundles` run
  (not run here) that the deb, rpm and AppImage still build and carry it.
- The allmend-server image: label `org.opencontainers.image.licenses="AGPL-3.0-or-later"` (was
  `LicenseRef-Proprietary`), a `source` label, and `LICENSE`/`NOTICE` copied to
  `/usr/share/doc/allmend-server/`; to be confirmed by the owner's `make smoke` run.
- app/scripts/licences.ts: the robust-predicates exception's reason no longer waits on the licence
  call (Unlicense is GPLv3-compatible).
- The CLI token (§3.3) as designed; one login per server per user now (before, a vault could hold
  its own); an old vault entry for a server already stored outside is dropped, not merged over it.
- README: "Notes" gains visual table editing and "Make into tasks" (built in the last two steps);
  "Contributing" and "Licence" rewritten; a pointer to the release notes.

2026-12-03, on the answers (§Q-a), step 12e:

- **Q9 (a)** the licence line: Settings ends with "About Allmend" (the licence line, a "Source
  code" link to the repository in the crates' metadata, and on the desktop "Third-party
  licenses"); the macOS About box shows the same lines under the copyright; all twelve locales
  (SPEC R-3.6.145). Linux and Windows have no app menu, so no About box: Settings is the place.
- **Q11 (a)** `THIRD-PARTY-NOTICES.txt` (a `.txt` so every system opens it): cargo-about 0.9.3
  (pinned in mise.toml, checksums in mise.lock; `about.toml` accepts exactly deny.toml's list)
  for the app's and the CLI's crates, a script over the two npm lockfiles for the JS side
  (`app/scripts/notices.ts`), written before every bundle through `tauri.bundle.json` (so `make
  bundles` and release.yml alike) and carried as a resource; checked against `cargo tree` and the
  lockfiles before it is written, and in the gate (`make notices-check`). Decision
  2026-12-03-bundles-carry-third-party-notices-made-with-cargo-about.
- Q7, Q10: nothing to build. Q8 and the history rewrite are step 12f (the owner's force-push).
