---
title: 'The AGPL is applied through SPDX lines, a NOTICE and a gate check; dependencies stay AGPL-compatible'
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [release, dependencies] # one or two of the spec's areas, e.g. invoicing
spec: ["5"]                  # the docs/SPEC.md section(s)
tests: [scripts/licence-check.test.sh]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The publishing pass (queue row 12; docs/proposals/publishing-pass.md) applies the licence chosen in
docs/decisions/2026-11-28-client-and-sync-server-are-agpl-3-0-open-source-the-gateway-.md
(AGPL-3.0-or-later). Until now the crates declared `LicenseRef-Proprietary`, the app `UNLICENSED`,
and deny.toml's allow list was written for a proprietary product.

## Decision

- `LICENSE` is the GNU text (https://www.gnu.org/licenses/agpl-3.0.txt) byte for byte, kept exact by
  `.gitattributes` (`-text`); `NOTICE` carries the holder's copyright line and the "or later"
  statement from the licence's "How to Apply"; `TRADEMARKS.md` keeps the name out of the licence.
  The holder, the per-file form and the trademark notice are the owner's questions Q1–Q3 of the
  proposal, built on the recommended answers (assumed 2026-12-02; confirmed by the product owner
  2026-12-03, decision 2026-12-03-the-publishing-pass-s-assumed-answers-are-confirmed-holder-s).
- Every source file (`.rs .ts .tsx .js .mjs .cjs .css .sh`) starts with
  `SPDX-License-Identifier: AGPL-3.0-or-later` (after a shebang). SQL migrations don't: sqlx checks
  an applied migration's checksum, so an edited migration breaks every existing database.
- `make licence-check` (in `make check`; `scripts/licence-check.sh`, tested by
  `scripts/licence-check.test.sh`) fails on a source file without the line, a `LICENSE` that isn't
  the GNU text, a crate or npm package with another licence, a holder that differs between NOTICE,
  `Cargo.toml` `authors`, `app/package.json` `author` and Tauri's `bundle.copyright`, and a version
  that differs between the crates, `app/package.json`, its lockfile and `tauri.conf.json`. `--fix`
  adds missing SPDX lines.
- Metadata: `[workspace.package]` `license = "AGPL-3.0-or-later"`, `authors`, `repository`,
  `publish = false` inherited by every crate; both npm packages `AGPL-3.0-or-later` and private;
  Tauri's `bundle.copyright`, `bundle.license` and `bundle.licenseFile` (the LICENSE travels in the
  bundles that take one; the macOS About box shows the copyright).
- deny.toml's allow list is now "licences compatible with AGPL-3.0", each checked against the FSF
  licence list (proposal §2): every entry already was; Unicode-3.0 and CDLA-Permissive-2.0 are not
  named on that list and are marked "verify". None of the MPL-2.0 crates carries Exhibit B. No
  GPL-family licence is added until a dependency needs one (proposal Q10).

## Alternatives turned down

- A full copyright and licence header in every file: 860 files carrying the holder's name, each to
  change with Q1; the SPDX line with the copyright in NOTICE is the REUSE specification's form.
- REUSE's own tool (`reuse lint`) as the gate check: a Python dependency fetched at run time for
  what a 100-line shell script checks, and it would also demand headers or `.license` files for
  every markdown, JSON and image file.
- Headers in SQL migrations: breaks applied databases (above).
- Keeping the allow list as "permissive only, compatible with proprietary distribution": no longer
  the policy that matters; the policy text now says what the list guarantees.

## Conventions taken during the build

- The holder appears in exactly four places, all checked to agree, so Q1 answered differently is a
  one-line change in each.
- The fuzz targets' crate keeps version 0.0.0 (never released) and is left out of the version check.
