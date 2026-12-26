# The gate: `make check` must pass before any work is called done (CLAUDE.md).
# Rust: fmt, clippy, coverage floors, cargo-deny. App: tsc, ESLint, Vitest with coverage, npm audit,
# npm licences. Both: jscpd.

# Pinned to the plugin version so local runs and CI agree (E6): the source by the commit the
# v$(DISCIPLINE_VERSION) tag points to (a tag can move), and its Python dependencies resolved as
# of a fixed date, so every run installs the same code.
DISCIPLINE_VERSION := 0.5.0
DISCIPLINE_COMMIT := ab52c4df65f159ec247cb59b53fd42d5fc74be1f
DISCIPLINE_DEPS_AS_OF := 2026-11-26T00:00:00Z
DISCIPLINE := uvx --exclude-newer $(DISCIPLINE_DEPS_AS_OF) --from "git+https://github.com/chaordic-io/discipline@$(DISCIPLINE_COMMIT)\#subdirectory=plugins/discipline" discipline
# jscpd is an exact devDependency of app/ (installed by `npm ci` from its lockfile, with
# app/.npmrc's ignore-scripts), never fetched unlocked at run time (E6).
JSCPD := app/node_modules/.bin/jscpd
# The app's installed dependencies. Defined before every rule that lists it as a prerequisite:
# make expands prerequisites as it reads each rule, so a later definition leaves them empty.
# mise's pinned tools (mise.toml) on every recipe's PATH, also when the shell doesn't activate
# mise. Expanded per recipe (`=`, not `:=`), so tools `make setup` installs during this same run
# are found by the recipes after it. Not on Windows: mise prints C:\ paths there and PATH is
# ';'-separated, so a ':' join would break it; mise-action or `mise activate` sets PATH there.
ifneq ($(OS),Windows_NT)
SHELL_PATH := $(PATH)
MISE_PATHS = $(shell PATH='$(SHELL_PATH)' mise bin-paths 2>/dev/null | paste -sd: -)
export PATH = $(if $(MISE_PATHS),$(MISE_PATHS):)$(SHELL_PATH)
endif
APP_DEPS := app/node_modules/.package-lock.json
# The web core's JavaScript adapters' installed dependencies, likewise.
WASM_JS_DEPS := crates/vault-wasm/js/node_modules/.package-lock.json
# Line coverage floors; raise them, never lower them to let a change through.
COVERAGE_MIN := 90
# The Tauri shell (crate vault-app, binary allmend-app): main/run, the native folder dialog and X11 hotkey registration need a real
# display and are covered by the desktop end-to-end suite, not unit tests. Ratchet: 67% on 2026-11-25.
COVERAGE_SHELL_MIN := 65

# `make portability` type-checks vault-core for every client target, read from rust-toolchain.toml
# (the one list, which CI installs too), so a target added there is checked here without a second copy.
PORTABLE_TARGETS := $(shell sed -n 's/^targets *= *//p' rust-toolchain.toml | tr -d '[]",')

.PHONY: check-parallel check-timed app-timing wasm-timing setup setup-test tools case-check name-check pipe-check licence-check notices-check image self-host self-host-test clean-stale clean-stale-test smoke smoke-test bundles bundle-smoke bundle-smoke-test portability check lint fmt-check clippy test coverage scale fuzz deny dup discipline-check app-lint app-test app-audit app-licences app-build e2e-programs app-e2e-desktop app-e2e-web perf wasm wasm-js-test

# The gate in two passes (decision 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone):
# every check that measures no time side by side (`-j`, each step's output kept together), then
# the ones that time themselves against a budget, one at a time on an otherwise idle machine, so
# nothing beside them skews what they measure. A failure in the first pass stops the gate.
# How many at once: half the cores, at most 8, one at a time below 8 cores (scripts/check-jobs.sh).
# One at a time when the script prints nothing (fails closed: never `-j` without a number).
CHECK_JOBS ?= $(or $(shell sh scripts/check-jobs.sh 2>/dev/null),1)
# `--output-sync` keeps each step's output together; GNU make 3.81 (macOS's /usr/bin/make) has
# none, and there the steps' lines interleave.
OUTPUT_SYNC := $(if $(filter 3.%,$(MAKE_VERSION)),,--output-sync=target)
# Cargo runs as many jobs as the machine has cores, as on its own; without this it reads make's
# job server from MAKEFLAGS, which make keeps from a recipe not marked `+`, and warns on every run.
export CARGO_MAKEFLAGS :=
check:
	$(MAKE) -j$(CHECK_JOBS) $(OUTPUT_SYNC) check-parallel
	$(MAKE) check-timed

check-parallel: setup-test bundle-smoke-test smoke-test self-host-test clean-stale-test case-check name-check pipe-check licence-check lint coverage portability deny dup discipline-check app-test app-audit app-licences notices-check wasm-js-test

check-timed: scale app-timing wasm-timing

# Everything building and testing needs, in one command: the pinned tools (mise), the Rust
# components and targets, the system libraries (sudo), npm packages, Playwright browsers and
# tauri-driver (scripts/setup.sh).
setup:
	sh scripts/setup.sh

# Every target that builds the app or installs its npm packages runs this first: if something is
# missing it says what and how to install it, and asks to install it (in a terminal; without one,
# only ALLMEND_AUTO_SETUP=1 installs), so a build never trips over a missing tool or library.
# On CI (CI set) it never installs: the workflow installs and pins what the job needs (E6).
# (ALLMEND_SETUP: inside `make setup`'s own make calls, it doesn't start itself again.)
tools:
	[ -n "$${ALLMEND_SETUP:-}" ] || sh scripts/setup.sh --ensure

setup-test:
	# Its own `make` calls read variables; without the gate's job server (a `-j` run's MAKEFLAGS), which
	# make keeps from a recipe not marked `+` and they would warn about.
	MAKEFLAGS= MFLAGS= sh scripts/setup.test.sh
	sh scripts/coverage.test.sh
	sh scripts/check-jobs.test.sh

# The bundle smoke's own test (its verdicts, vault check and pinned images); the smoke itself needs
# Docker and the bundles: `make bundle-smoke`.
bundle-smoke-test:
	sh scripts/bundle-smoke.test.sh
	sh scripts/bundle-smoke-macos.test.sh

# Paths, folders and modules that differ only in letter case (macOS, Windows). Its own test runs first.
case-check:
	sh scripts/case-check.test.sh
	sh scripts/case-check.sh

# The product's earlier name appears nowhere outside history (allow-list in the script; decision
# 2026-11-29-the-product-is-renamed-to-allmend). Its own test runs first.
name-check:
	sh scripts/name-check.test.sh
	sh scripts/name-check.sh

# No reader that stops early (`grep -q`, `head`) ends a pipe under pipefail, in the workflows and
# the scripts that set it: the writer fails on the closed pipe at random (scripts/pipe-check.sh).
pipe-check:
	sh scripts/pipe-check.test.sh
	sh scripts/pipe-check.sh

# AGPL-3.0-or-later everywhere: the SPDX line in every source file, LICENSE as the GNU text, the
# crates' and packages' licence, one copyright holder and one version (docs/proposals/publishing-pass.md
# §3.1). `sh scripts/licence-check.sh --fix` adds missing SPDX lines. Its own test runs first.
licence-check:
	sh scripts/licence-check.test.sh
	sh scripts/licence-check.sh

# The fixer's quick check: formatting and clippy with warnings as errors.
lint: fmt-check clippy app-lint

fmt-check:
	cargo fmt --all --check

clippy:
	cargo clippy --workspace --all-targets --locked -- -D warnings
	# The web build's bindings compile only for wasm32; lint them there too (its tests need native deps).
	cargo clippy -p vault-wasm -p pdf-wasm --target wasm32-unknown-unknown --locked -- -D warnings

test:
	cargo test --workspace --locked

# Runs the tests under coverage instrumentation and fails below the floor: the workspace's test
# programs side by side (scripts/coverage.sh, built in target/coverage so no other cargo run in the
# tree replaces or deletes a program while it runs), then the shell's.
# The shell's run has its own target dir: cargo-llvm-cov reports on every instrumented binary in
# its target dir, so a shared one lets stale vault-app binaries (built against an older vault-core)
# count every vault-core function a second time, never executed.
coverage:
	sh scripts/coverage.sh $(COVERAGE_MIN) vault-app
	CARGO_TARGET_DIR=$(CURDIR)/target/coverage-app cargo llvm-cov -p vault-app --locked --fail-under-lines $(COVERAGE_SHELL_MIN)

# The scale benchmarks a debug or coverage build is too slow for (R-3.2.40: insights at 100,000
# notes; decision 2026-12-01-insights-keep-their-counters-in-the-index-and-history-s-dail): each is an
# `#[ignore]`d test of vault-core named `scale_…` that fails over its bound, run here in a release
# build, one at a time so they time nothing but themselves. (Other ignored tests are measurements,
# not checks, and stay out.) vault-core's `benchmarks_are_named_for_make_scale` keeps the
# names and the ignore marker together, and this target fails when no benchmark ran. Their time
# budgets (test_support::bench::within) fail here, on the reference machine; CI sets
# ALLMEND_SCALE_BUDGETS=report, which checks the results and only reports a time over budget
# (`--show-output`, so a passing benchmark's `perf:` lines reach the log).
scale:
	@out=$$(cargo test -p vault-core --release --locked --lib -- --ignored --test-threads=1 --show-output ::scale_ 2>&1); \
	status=$$?; printf '%s\n' "$$out"; \
	[ $$status -eq 0 ] || exit $$status; \
	printf '%s\n' "$$out" | grep -q 'test result: ok\. [1-9]' || { echo "make scale: no scale benchmark ran" >&2; exit 1; }

# Fuzzing (cargo-fuzz, libFuzzer; R-3.2.48's PDF helper, R-3.1.69's table ops, R-3.10.53's procedure items): each target for
# FUZZ_SECONDS, the PDF ones seeded with the PDF corpus, every target with its committed seeds in
# crates/vault-core/fuzz/seeds/<target> (the corpus itself is gitignored). Pinned like the other
# ad-hoc tools: a dated nightly (`rustup toolchain install $(FUZZ_NIGHTLY)` once) and cargo-fuzz installed locked
# under target/tools; the fuzz workspace builds from its own Cargo.lock (fetched `--locked`), which
# `make deny` checks. Not in `check` (the same properties run bounded there as proptests,
# crates/vault-core/src/pdf/tests.rs, tests/format/table_props.rs and src/session/procedure_edit/tests.rs).
FUZZ_SECONDS ?= 300
FUZZ_NIGHTLY := nightly-2026-11-01
CARGO_FUZZ_VERSION := 0.13.2
CARGO_FUZZ := $(CURDIR)/target/tools/bin/cargo-fuzz
# libFuzzer flags a target needs beyond the time limit: the PDF page loop runs a whole page.
FUZZ_FLAGS_pdf_page_loop := -timeout=10 -rss_limit_mb=2048

$(CARGO_FUZZ):
	cargo install --locked cargo-fuzz@$(CARGO_FUZZ_VERSION) --root $(CURDIR)/target/tools

fuzz: $(CARGO_FUZZ)
	mkdir -p crates/vault-core/fuzz/corpus/pdf_page_loop
	cp crates/vault-core/tests/pdf/*.pdf crates/vault-core/fuzz/corpus/pdf_page_loop/
	for d in crates/vault-core/fuzz/seeds/*/; do \
	  t=$$(basename $$d); mkdir -p crates/vault-core/fuzz/corpus/$$t && cp $$d* crates/vault-core/fuzz/corpus/$$t/ || exit 1; \
	done
	# cargo-fuzz has no --locked: fails here instead when the lockfile would change.
	cargo fetch --locked --manifest-path crates/vault-core/fuzz/Cargo.toml
	# Every target fuzz/Cargo.toml lists, so a new one is never left out; none listed fails.
	cd crates/vault-core && targets=$$(RUSTUP_TOOLCHAIN=$(FUZZ_NIGHTLY) $(CARGO_FUZZ) fuzz list --fuzz-dir fuzz) || exit 1; \
	  test -n "$$targets" || { echo "make fuzz: no fuzz targets listed"; exit 1; }; \
	  for t in $$targets; do \
	    case $$t in pdf_page_loop) flags="$(FUZZ_FLAGS_pdf_page_loop)";; *) flags="";; esac; \
	    RUSTUP_TOOLCHAIN=$(FUZZ_NIGHTLY) $(CARGO_FUZZ) fuzz run $$t --fuzz-dir fuzz -- -max_total_time=$(FUZZ_SECONDS) $$flags || exit 1; \
	  done

# `make print-VAR` prints a variable as the recipes get it, for scripts/setup.test.sh (a target
# rather than `make --eval`, which macOS's /usr/bin/make, GNU make 3.81, doesn't have; 2026-12-11).
print-%:
	@echo "$($*)"

# The core must compile for every client platform: web (WASM), Android, iOS, macOS and Windows
# (docs/decisions/2026-11-25-web-desktop-and-mobile-are-equal-clients-web-client-in-phase.md).
# Type-checks only; linking and running on devices is the desktop and mobile CI's job.
portability:
	for t in $(PORTABLE_TARGETS); do cargo check -p vault-core --locked --target $$t || exit 1; done

# The fuzz targets are their own workspace (nightly, libFuzzer), outside the root's lockfile:
# their Cargo.lock is checked against the same deny.toml for licences, advisories, bans and
# sources. libfuzzer-sys is "(MIT OR Apache-2.0) AND NCSA": deny.toml allows NCSA for that crate
# alone (assumed 2026-12-02, confirmed by the owner 2026-12-08; decision 2026-12-02-ncsa-is-allowed-for-libfuzzer-sys-only).
# The product's workspace never links libfuzzer-sys, so its run is told the exception is not
# encountered there by design; the fuzz run, which does, fails if the exception goes stale (a new
# libfuzzer-sys is then NCSA without an exception).
# The crates.io index is fetched first: the yanked-crate check reads it, and a stale local copy
# passed a lockfile CI refused (serde 1.0.229, yanked; 2026-12-11).
deny:
	cargo deny --locked fetch index
	cargo deny --locked check -A license-exception-not-encountered
	cargo deny --manifest-path crates/vault-core/fuzz/Cargo.toml --config deny.toml --locked fetch index
	cargo deny --manifest-path crates/vault-core/fuzz/Cargo.toml --config deny.toml --locked check licenses advisories bans sources

# The starter templates (crates/vault-core/src/vault/starter/<locale>/*.md, R-3.1.88) are per-locale
# text catalogues like the UI's locales: a language's variants (en-US/en-GB, de-DE/de-CH) share
# most of their words by nature, so they are left out as the catalogues are.
dup: $(APP_DEPS)
	$(JSCPD) --min-tokens 60 --threshold 0 --reporters console --exit-code 1 --ignore "**/locales/*.json,**/vault/starter/*/*.md,**/snapshots/**,**/golden/**,**/proptest-regressions/**,**/coverage/**" crates app/src app/src-tauri/src

discipline-check:
	$(DISCIPLINE) check

# The app (app/): installed from the lockfile, with no install scripts (app/.npmrc). APP_DEPS is
# set near the top, before the first rule that names it.
$(APP_DEPS): app/package.json app/package-lock.json | tools
	cd app && npm ci

# Type checks (strict) and ESLint with zero warnings.
app-lint: $(APP_DEPS) wasm
	cd app && npx tsc -b && npx eslint . --max-warnings 0

# Vitest with the coverage thresholds in app/vite.config.ts; includes the catalogue completeness test.
app-test: $(APP_DEPS) wasm
	cd app && npx vitest run --coverage

app-timing: $(APP_DEPS) wasm
	# The timing claims a coverage run can't measure, again without it: every *.timing.test.ts
	# (app/src/test/timing.ts; app/src/test/timingFiles.test.ts keeps them named so).
	# One file at a time (--no-file-parallelism): a timing taken while another file runs measures
	# the machine, not the code (R-3.6.154; decision 2026-12-04-timing-claims-take-the-best-run-and-run-alone).
	cd app && npx vitest run .timing.test. --no-file-parallelism

# Known vulnerabilities in what ships (dev tools excluded).
app-audit: $(APP_DEPS)
	cd app && npm audit --omit=dev

# Licences of what ships on the npm side, against deny.toml's allow list (cargo-deny sees only
# Cargo; E6). Exceptions, each pinned to a version with its reason, are in app/scripts/licences.ts.
app-licences:
	cd app && node scripts/licences.ts ../deny.toml package-lock.json ../crates/vault-wasm/js/package-lock.json

# THIRD-PARTY-NOTICES.txt (R-3.6.145): generated as for a bundle (cargo-about over the app's and
# the CLI's crates, the npm lockfiles' shipped packages) and checked to list every crate `cargo tree`
# resolves for them and every shipped package, without writing it (app/scripts/notices.ts); then
# the same for the server image's (R-3.8.19: the server's crates and the web app's).
notices-check: $(APP_DEPS) $(WASM_JS_DEPS)
	cd app && node scripts/notices.ts --check && node scripts/notices.ts --check --for image

# The production web build and the desktop binary (unbundled; packaging comes with releases).
app-build: $(APP_DEPS) wasm
	cd app && npx tauri build --no-bundle

# End-to-end journeys (slow suites, run by the main session; not in `check`). Playwright drives
# the web build; the desktop app is driven through tauri-driver (WebDriver) under Xvfb when there is
# no display. Linux needs webkit2gtk-driver and glibc's locale sources (the journeys build the
# locales they use into target/e2e-locales with localedef); see .agents/ENVIRONMENT.md.
TAURI_DRIVER_VERSION := 2.1.0
TAURI_DRIVER := $(CURDIR)/target/tools/bin/tauri-driver
E2E := cd app/src/test/e2e && npx playwright test --config playwright.config.ts
# How many web journeys run at once (each a browser context of its own).
E2E_WEB_WORKERS ?= 6
XVFB := $(if $(DISPLAY),,xvfb-run -a -s "-screen 0 1440x900x24")

$(TAURI_DRIVER):
	cargo install --locked tauri-driver@$(TAURI_DRIVER_VERSION) --root $(CURDIR)/target/tools

# What the journeys run beside the app. The CLI: an agent on the Agents page (agentsPage.e2e.ts),
# another person's computer in the app-sync journeys, and the PDF helper the desktop app runs from
# beside its program (R-3.2.48, pdfSearch.e2e.ts): both in target/debug. The sync server the
# app-sync journeys start (src/test/e2e/syncServer.ts; desktop and web), built here into its own
# target folder, so a cold build never runs inside a journey's time limit (the journey's own build
# is then up to date at once). All three builds into that folder (here, syncServer.ts and
# crates/test-support/src/server.rs, BUILD_VARS_LEFT_OUT) leave out the same variables: the
# coverage run's flags, its rustc wrapper and cargo-llvm-cov's own variables. Cargo does not count
# the wrapper in its fingerprint, so one build under it leaves an instrumented server that the
# others take as up to date (task app-sync/19).
e2e-programs:
	cargo build -p vault-cli --locked
	unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LLVM_PROFILE_FILE RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER \
		$$(env | sed -n 's/^\([A-Za-z0-9_]*CARGO_LLVM_COV[A-Za-z0-9_]*\)=.*/\1/p'); \
		CARGO_TARGET_DIR=target/allmend-server-e2e cargo build -p allmend-server --bin allmend-server --locked

app-e2e-desktop: $(APP_DEPS) $(TAURI_DRIVER) wasm e2e-programs
	cd app && npx tauri build --debug --no-bundle
	TAURI_DRIVER=$(TAURI_DRIVER) $(XVFB) sh -c '$(E2E) --project=desktop'

# The web journeys run on the production build; the app-sync ones (webSync.e2e.ts) have the sync
# server serve that build (`[web] dir`, app/dist) and load it from there.
app-e2e-web: $(APP_DEPS) wasm e2e-programs
	cd app && npx playwright install chromium webkit && npm run build
	# Several journeys at once, each in its own browser context; then the ones that time frames
	# (TIMED in playwright.config.ts), alone, so nothing beside them skews what they measure.
	E2E_WEB=1 E2E_UNTIMED=1 sh -c '$(E2E) --workers=$(E2E_WEB_WORKERS) --project=web-chromium --project=web-webkit'
	E2E_WEB=1 E2E_TIMED=1 sh -c '$(E2E) --workers=1 --project=web-chromium --project=web-webkit'

# The rendering budgets (R-3.6.154): every place and interaction timed from its input to the
# frame after the page settled, in the release builds (the desktop app through tauri-driver, the
# web build in Chromium and WebKit), on the large vault app/scripts/perfVault.ts writes; a case
# over its budget fails (app/src/test/e2e/perf.e2e.ts; PERF_ASSERT=0 reports only). A slow suite
# the main session runs on an otherwise idle machine, like the scale benchmarks. Results:
# test-results/perf/<target>.jsonl. The desktop binary is read where `tauri build` wrote it: under
# CARGO_TARGET_DIR when one is set (agents use their own), else target/, as the e2e fixtures do.
perf: $(APP_DEPS) $(TAURI_DRIVER) wasm
	cd app && npx tauri build --no-bundle
	cd app && npx playwright install chromium webkit && npm run build
	PERF=1 TAURI_DRIVER=$(TAURI_DRIVER) E2E_APP="$${CARGO_TARGET_DIR:-$(CURDIR)/target}/release/allmend-app" $(XVFB) sh -c '$(E2E) perf --project=desktop'
	PERF=1 E2E_WEB=1 sh -c '$(E2E) perf --project=web-chromium --project=web-webkit'

# --- Packaging and slow suites (not part of `check`; the main session runs them) -----------------

ALLMEND_SERVER_IMAGE ?= allmend-server:local

# The allmend-server container image (deploy/allmend-server/Dockerfile), with the web app it serves
# at `/`, built in the image from the same files. The build context is only the files git
# knows about (tracked or not ignored), so target/ and node_modules/ never reach the builder.
image:
	git ls-files -z -co --exclude-standard | tar --null -T - --ignore-failed-read -cf - 2>/dev/null \
	  | docker build -f deploy/allmend-server/Dockerfile -t $(ALLMEND_SERVER_IMAGE) -

# Set up and start a self-hosted server from this checkout in one go: deploy/.env, the image,
# compose, ready (deploy/self-host.sh; deploy/README.md "Run it"). `make self-host PORT=8090`.
self-host:
	bash deploy/self-host.sh $(if $(PORT),--port $(PORT))

# The self-host script's own test (fake docker; part of `make check`).
self-host-test:
	bash deploy/self-host.test.sh

# Free the space in target/ that no build uses any more: units and caches nothing read for DAYS
# (default 1) days, old coverage files (scripts/clean-target.sh); best after a verified point.
# `make clean-stale DAYS=3`; `make clean-stale ALL=1` empties target/ but the tools and locales;
# `scripts/clean-target.sh --dry-run` lists first.
clean-stale:
	bash scripts/clean-target.sh $(if $(DAYS),--days $(DAYS)) $(if $(ALL),--all)

# The target cleanup's own test, on a made-up target folder (part of `make check`).
clean-stale-test:
	bash scripts/clean-target.test.sh

# The self-hosting smoke's own test (fake docker; part of `make check`).
smoke-test:
	bash deploy/smoke.test.sh

# The self-hosting smoke test: the image, deploy/compose.yml, and the critical path through the
# HTTP API (deploy/smoke.sh): sync by device token, the web app the image serves at `/`, a cookie
# sign-in and sync round, and an agent on the server through `/mcp`. Leaves nothing running.
smoke: image
	deploy/smoke.sh $(ALLMEND_SERVER_IMAGE)

# The desktop bundles for Linux (deb, rpm, AppImage), unsigned, into target/release/bundle/, each
# with the `allmend` CLI beside the app (tauri.bundle.json, app/scripts/sidecar.ts; R-3.6.74) and
# THIRD-PARTY-NOTICES.txt among its resources, written first (app/scripts/notices.ts, cargo-about;
# R-3.6.145).
# APPIMAGE_EXTRACT_AND_RUN lets linuxdeploy run without FUSE (containers, CI).
# The old bundles are removed first: every build has the same file names, so a failed build must
# not leave an earlier one looking current.
# The desktop bundles this OS can make: deb, rpm and AppImage on Linux; the app and dmg on macOS
# (signed ad-hoc, tauri.conf.json; Apple silicon only). BUNDLE_TARGET builds for another target
# triple, as release.yml does (`BUNDLE_TARGET=aarch64-apple-darwin`); by default the host's.
# BUNDLE_OS (`uname -s` by default) picks the formats; BUNDLE_OUT is where the bundler leaves them
# (not BUNDLE_DIR: that is the smoke scripts' own override of where to read bundles from, and a
# makefile assignment would replace the value set in the environment; scripts/setup.test.sh checks it).
# release.yml's desktop matrix names the same formats and folder for each OS, kept equal to these
# by scripts/setup.test.sh (`make print-BUNDLE_FORMATS BUNDLE_OS=...`).
#
# On macOS the bundler runs `xattr -cr` on the app, which only Apple's /usr/bin/xattr understands;
# a Python environment with the `xattr` package puts its own `xattr` (no -r) earlier on PATH (a
# mise Python did, 2026-12-11: "failed to run xattr: option -r not recognized"). So the bundler's
# PATH starts with target/tools/apple, which holds links to Apple's own (scripts/apple-tools.sh).
# CI=true makes the bundler skip the Finder AppleScript that lays out the dmg window (a terminal
# without Automation permission for Finder fails it), so the dmg is built as release.yml builds it,
# where GitHub sets CI; only setup.sh --ensure reads CI otherwise, and it runs before, in `tools`.
# apple-tools.sh runs first, on its own (APPLE_TOOLS): when it fails or prints nothing the build
# stops, rather than going on with an empty first PATH entry (the current folder) and the wrong
# xattr. scripts/setup.test.sh checks this.
BUNDLE_OS ?= $(shell uname -s)
APPLE_TOOLS ?= sh "$(CURDIR)/scripts/apple-tools.sh" "$(CURDIR)/target/tools/apple"
ifeq ($(BUNDLE_OS),Darwin)
BUNDLE_FORMATS := app,dmg
BUNDLE_SMOKE := sh scripts/bundle-smoke-macos.sh
BUNDLE_ENV = tools=$$($(APPLE_TOOLS)) && test -n "$$tools" || exit 1; export CI=true PATH="$$tools:$$PATH";
else
BUNDLE_FORMATS := deb,rpm,appimage
BUNDLE_SMOKE := sh scripts/bundle-smoke.sh
BUNDLE_ENV =
endif
BUNDLE_TARGET ?=
export BUNDLE_TARGET
BUNDLE_OUT = target/$(if $(BUNDLE_TARGET),$(BUNDLE_TARGET)/)release/bundle
bundles: $(APP_DEPS) wasm
	rm -rf $(BUNDLE_OUT)
	$(BUNDLE_ENV) cd app && APPIMAGE_EXTRACT_AND_RUN=1 npx tauri build --bundles $(BUNDLE_FORMATS) $(if $(BUNDLE_TARGET),--target $(BUNDLE_TARGET)) --config src-tauri/tauri.bundle.json

# "Starts on a clean machine" (R-3.6.138): the bundles `make bundles` left in target/release/bundle,
# each installed on clean distribution images in containers (the deb on Ubuntu 22.04, 24.04 and
# Debian 12 with apt, the rpm on Fedora with dnf, the AppImage on all of them and Arch) and started
# on an empty folder (scripts/bundle-smoke.sh). Needs Docker or Podman; tests the bundles as they
# are, so run `make bundles` first. A run on an image older than the build machine's glibc is
# reported as not expected; release builds are made on Ubuntu 22.04, where none is.
# On macOS: the app's notices, ad-hoc signature and architectures, and the app from the dmg started
# on an empty folder (scripts/bundle-smoke-macos.sh).
bundle-smoke:
	$(BUNDLE_SMOKE)

# The web client's core: vault-core as WASM (crates/vault-wasm) and its JavaScript storage adapters
# (WASM_JS_DEPS is set near the top, with APP_DEPS).
$(WASM_JS_DEPS): crates/vault-wasm/js/package.json crates/vault-wasm/js/package-lock.json | tools
	cd crates/vault-wasm/js && npm ci

# The web build's WebAssembly modules, here rather than in an npm script: npm runs its scripts
# with cmd.exe on Windows, which leaves a POSIX default expansion of CARGO_TARGET_DIR as it is (the
# Windows desktop build failed on it, 2026-12-04); make's shell is a POSIX sh on every OS. The
# adapters' `npm run build:wasm` runs this target.
WASM_OUT = $${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm-release
wasm: tools $(WASM_JS_DEPS)
	cargo build -p vault-wasm -p pdf-wasm --profile wasm-release --target wasm32-unknown-unknown --locked
	wasm-bindgen --target web --out-dir crates/vault-wasm/pkg "$(WASM_OUT)/vault_wasm.wasm"
	wasm-bindgen --target web --out-dir crates/pdf-wasm/pkg "$(WASM_OUT)/pdf_wasm.wasm"

# Type checks, the adapters' tests with coverage, and the Node test that drives the built .wasm.
wasm-js-test: wasm
	cd crates/vault-wasm/js && npx tsc --noEmit && npx vitest run --coverage

# The frame budgets a coverage run can't measure, again without it: every *.timing.test.ts
# (decision 2026-11-30-timing-claims-…; app/src/test/timingFiles.test.ts keeps them named so), in
# the gate's timed pass.
wasm-timing: wasm
	cd crates/vault-wasm/js && npx vitest run .timing.test. --no-file-parallelism
