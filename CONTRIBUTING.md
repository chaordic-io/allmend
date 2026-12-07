# Contributing to Allmend

Thank you for wanting to help. This page says what a contribution needs, how to set up, and how a
change gets in.

## The contributor licence agreement

Every contribution needs a signed contributor licence agreement (CLA). Allmend is licensed under the
GNU AGPL 3.0 or later; the CLA lets the project's copyright holder keep offering the code under
other licences as well. **The agreement is not published yet. It will be linked here before
contributions are accepted**; until then, pull requests can't be merged. Issues and discussion are
welcome now.

## How work is organised

- **The spec comes first.** Behaviour is specified in [`docs/SPEC.md`](docs/SPEC.md) and the
  detailed design in [`docs/spec/`](docs/spec/). Read the section your change touches, and update
  it in the same change when behaviour changes.
- **New features start as a proposal** in [`docs/proposals/`](docs/proposals/), from
  [`TEMPLATE.md`](docs/proposals/TEMPLATE.md), with the open questions listed.
- **Decisions are written down**, one file each in [`docs/decisions/`](docs/decisions/): what
  triggered it, who decided, the decision and the alternatives turned down. Before proposing
  something, check whether it was turned down already.
- **[`CLAUDE.md`](CLAUDE.md) holds the binding rules** for people and agents alike: tests for
  everything (property tests for parsers and the merge, real services instead of mocks), quiet
  logs, strict lint, the markdown files as the only source of truth, one implementation of the
  format (`vault-core`), minimal writes, and translations written for each market.
- Agents working on the repository start from [`.agents/README.md`](.agents/README.md).

## Setting up

Every tool version is pinned in [`mise.toml`](mise.toml) (Rust, Node, uv, cargo-deny,
cargo-llvm-cov, wasm-bindgen); the Rust components and targets are in
[`rust-toolchain.toml`](rust-toolchain.toml).

1. Install [mise](https://mise.jdx.dev/) (on Arch and macOS, step 2 does it for you).
2. Run `make setup` in the repository. It installs the pinned tools, the Rust components and
   targets, the system libraries Tauri 2 needs (apt, dnf or pacman, through sudo), the npm
   packages, the Playwright browsers and tauri-driver, and then checks that everything is there
   (`sh scripts/setup.sh --check`). Every build target runs the same check first; when something is missing it
   lists it with the command that installs it and asks "Install what building needs now? [Y/n]"
   (outside a terminal it fails instead, unless `ALLMEND_AUTO_SETUP=1`), so a build never depends
   on what an earlier command left behind. That installs only what building needs; the tests' own
   packages (Xvfb, the Playwright browsers, tauri-driver) come from `make setup`.
3. Install Docker or Podman: the tests start real services (SeaweedFS as the S3-compatible store,
   Postgres) in containers.

## The gate

`make check` must pass before a change is done; CI runs it on every push and pull request. It runs:

- `make name-check` and `make licence-check` (every source file starts with
  `SPDX-License-Identifier: AGPL-3.0-or-later`; `sh scripts/licence-check.sh --fix` adds the line
  to new files);
- `cargo fmt --check`, `cargo clippy -D warnings` (also for the WebAssembly target), and ESLint and
  TypeScript's strict checks for the app;
- the Rust tests under coverage with a line floor, the scale benchmarks, the portability checks
  for every client platform, and the app's and the WebAssembly adapters' tests with coverage;
- `cargo deny check` and `make app-licences` (only licences compatible with the AGPL; see
  [`deny.toml`](deny.toml)), `npm audit`, duplicate-code detection, and the workflow check
  (`discipline check`).

`make test` runs the Rust tests without coverage, `cargo test -p <crate>` one crate, and `make lint`
the quick formatting and lint checks.

Slower suites run before a release rather than on every change: `make app-e2e-desktop` and
`make app-e2e-web` (end-to-end journeys against the desktop app and the web build), `make bundles`
(the Linux desktop bundles), `make smoke` (the server's container image and its self-hosting smoke
test) and `make fuzz`. [`.agents/ENVIRONMENT.md`](.agents/ENVIRONMENT.md) lists the extra system
packages they need.

## Review

Changes are reviewed in an incremental review loop (`/discipline:review-loop`, from the
[discipline](https://github.com/chaordic-io/discipline) plugin): the repository is split into review
units ([`.claude/review/units.json`](.claude/review/units.json)), each reviewed through the lenses
that apply to it (architecture, behaviour, security, tests, localisation and others). Findings are
checked by a second reader before they are fixed, and questions that only the product owner can
answer are raised as questions, never guessed. A pull request is reviewed the same way.

## Pull requests

- One change per pull request, with its tests, its spec update and, when it settles a question,
  its decision.
- Every bug fix comes with a regression test that fails without the fix.
- User-visible text goes through the translation catalogues in
  [`app/src/i18n/locales/`](app/src/i18n/locales/), in all twelve locales.
- Don't change an existing test's expectation unless the spec or a decision says the old one was
  wrong, and cite it in the test.
