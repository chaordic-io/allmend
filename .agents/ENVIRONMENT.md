# Environment

## Where the agent runs

- **The container or VM:** a rig sandbox (Docker container, https://github.com/wfaler/rig) configured
  by `.rig.yml`, on a Linux host (CachyOS until 2026-11-30, then Ubuntu 26.04; the container is Debian 12). The repo is mounted at `/workspace`. rig keeps Claude's
  state in `.rig/claude` (git-ignored).
- **Docker:** really rootless Podman on the host (6.2.1 on CachyOS, 5.7.0 since 2026-11-30), behind the Docker API. This container is on
  the `podman` network (10.88.0.3).
  - Bind mounts resolve against host paths, so a scratch file mounted with `-v` is not found. Copy
    files in with `docker cp` or testcontainers' `with_copy_to`.
  - From here, a sibling container's own IP works, and so do published ports via the gateway
    (10.88.0.1) and `host.docker.internal`. **`localhost` does not**, and that is testcontainers'
    default `get_host()`. The shared harness in `crates/test-support` (used by every crate's
    tests) tries the working addresses in order. `127.0.0.1:<published port>` is this container's own port, where another
    test's server can listen: readiness checks must know who answered (`is_seaweed`, `speaks_postgres`;
    gate 2026-12-25 took a local server for SeaweedFS).
  - Rootless Podman races when allocating random host ports for containers started at the same
    moment ("address already in use"), and testcontainers leaks the container whose start failed.
    Publish only the ports needed, use unique container names, and on exactly that error remove the
    container and retry.
- **Disk:** the volume is shared with the host. At 98 GB it filled up twice on 2026-11-30 (a full
  gate builds about 30 GB of `target/`, bundles more); the owner extended it to 914 GB the same day.
  If it ever runs low again: everything under `target/` is derived and can be deleted between stages.
- **Command sandbox:** network access to GitHub works (git ls-remote, uvx fetching from GitHub).
- **Tool versions:** pinned in `mise.toml` (rust, node, uv); run `mise install` after a fresh container.
  `.rig.yml` also installs node, python, go and rust globally; `mise.toml` wins inside the repo.
- **What survives a restart:** only the repo (including `.claude/` and `.agents/`). The agent's memory
  directory and temporary files may not.

## Setting up on another computer (the session moved on 2026-11-30)

1. Clone `git@github.com:chaordic-io/allmend.git`; copy the git-ignored private notes by hand.
2. `make setup` (scripts/setup.sh; owner 2026-12-03: one command, no reliance on the machine's state):
   mise tools, the rust-toolchain.toml components and targets (added explicitly, because mise's
   `RUSTUP_TOOLCHAIN` stops rustup adding them: "can't find crate for `core`" on wasm32, 2026-11-30),
   the system packages (apt incl. the e2e ones; dnf and pacman: build + Xvfb, from Tauri's page,
   not run here), npm packages, Playwright browsers, tauri-driver. Installs mise itself on Arch and
   macOS only. Docker or Podman by hand. Every build target runs `make tools` (`setup.sh --ensure`) first: lists what
   is missing with the install command and asks; no terminal: fails unless `ALLMEND_AUTO_SETUP=1`. It installs only what building needs (no Xvfb, Playwright browsers or tauri-driver: `make setup` does; owner 2026-12-07). The Makefile puts `mise bin-paths` on PATH,
   so an unactivated shell works.
3. The discipline plugin: opening the repo in Claude Code offers to install it from
   `.claude/settings.json` (marketplace `chaordic`, GitHub `chaordic-io/discipline`). If not:
   `/plugin marketplace add chaordic-io/discipline`, `/plugin install discipline@chaordic`, then
   `/reload-plugins`. The gate pins discipline 0.5.0 itself (Makefile, via `uvx`); the plugin should be
   0.5.0 too (`/plugin` lists the installed version).
4. `make check`, then start the session with the prompt in `.agents/RESUME.md`.

## Long-lived containers

None yet.

## Test infrastructure

None yet. Planned: testcontainers-rs for Postgres and SeaweedFS (`chrislusf/seaweedfs`, `server -s3`) in `allmend-server` tests.

**Agent CLIs for the Connect tests** (`app/src-tauri/tests/connect_cli.rs`): CI's gate job installs
Claude Code and Copilot CLI at the versions in `.github/workflows/check.yml` and runs with
`CONNECT_CLIS=required`, so their tests fail there when a CLI is missing (decision
2026-12-22-the-agent-clis-are-installed-pinned-in-ci-only). Here, a test whose CLI isn't on `PATH`
skips. On 2026-12-22 this container had `claude` (in `~/.local/bin`, the user's own) and `gemini`,
but no `copilot`. To run them as CI does, install the same versions into a scratch folder with the
workflow's `npm install --global --prefix <folder> ...` line, put `<folder>/bin` first on `PATH`
and set `CONNECT_CLIS=required`. Never install them into the repo (no `package.json` may name them).

## Deployment

Nothing deployed. `allmend-server` will ship as a container image; desktop apps as signed packages per OS;
mobile through the app stores.

## Gotchas

- The Tauri system libraries are installed by hand with apt (sudo works without a password). A
  rebuilt container loses them. Reinstall with:
  `sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev pkg-config xvfb`
  (the same list as `.github/workflows/check.yml`).
- End-to-end suites need more system packages, installed with sudo apt-get (lost on rebuild):
  - `webkit2gtk-driver` (for `/usr/bin/WebKitWebDriver`, used by tauri-driver);
  - Playwright WebKit deps: `libevent-2.1-7 libnotify4 fonts-freefont-ttf fonts-ipafont-gothic fonts-liberation fonts-noto-color-emoji fonts-tlwg-loma-otf fonts-unifont fonts-wqy-zenhei xfonts-scalable`;
  - `locales` (glibc's locale sources in `/usr/share/i18n/locales` and `localedef`). WebKitGTK takes the UI language from `setlocale`, which falls back to English for a locale the system hasn't generated; the desktop journeys therefore build each locale they use into `target/e2e-locales` (LOCPATH, no root; app/src/test/e2e/fixtures.ts `localeEnv`), so nothing needs enabling in `/etc/locale.gen`.
  Playwright browsers go to `~/.cache/ms-playwright`. tauri-driver is installed by `make app-e2e-desktop` into `target/tools`.
- `docker compose` isn't installed in the container. The official plugin v2.40.3 (checksum verified) was put in `~/.docker/cli-plugins/`, which a rebuilt container loses; reinstall it for `make smoke`. Podman ignores an image's own `HEALTHCHECK`, so compose defines its own.
- `deploy/compose.yml` publishes allmend-server on the host's loopback by default, which this container
  cannot reach; inside a container (`/run/.containerenv` or `/.dockerenv`) `deploy/smoke.sh` joins
  the stack's compose network for the run (`docker network connect`, undone at teardown) and
  reaches allmend-server at its container address. It no longer publishes on 0.0.0.0 (review finding
  infra#1). Another podman network's container IPs are not reachable from here, and a port
  published on the gateway address (10.88.0.1:…) never starts.
- **Checking the AppImage:** `XDG_CONFIG_HOME=$(mktemp -d) APPIMAGE_EXTRACT_AND_RUN=1 timeout 20 xvfb-run -a target/release/bundle/appimage/Allmend_*_amd64.AppImage $(mktemp -d)`
  (a fresh config and a fresh folder each time: the app remembers folders in `mounts.json` and,
  rightly, never re-initialises a remembered one that lost its `.allmend/`, R-3.6.33);
  exit 124 (the timeout) and the vault's files in the folder is a pass. Expected noise: the binfmt
  bypass's "child exited with code 15" (the timeout's SIGTERM) and tauri_utils' "`APPDIR` or
  `APPIMAGE` … not detected as an AppImage" (extract-and-run runs it outside `/tmp/.mount_*`, which
  tauri-utils 2.10.4 lib.rs:302 expects; no FUSE here). Neither comes from the app.
- `make image` sends only git-tracked files as the build context (`target/` is tens of GB).
- Parallel agents use separate `CARGO_TARGET_DIR`s under `target/agent-*` so they don't block on
  cargo's build lock. The gate uses the default `target/`.
- Coverage: cargo-llvm-cov reports on every instrumented binary in its target dir, packages it
  didn't run included. Stale binaries built against older source count each function again as
  never run (2026-11-26: vault-core showed 48% instead of 93%). So `make coverage` runs vault-app
  in `target/coverage-app`; if coverage drops for no reason, compare `llvm-cov report` on one
  test binary with the full report, or `cargo llvm-cov clean --workspace`.
- The gate runs in two passes (decision 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone):
  `check-parallel` side by side (`make -j8` here, `-j1` below 8 cores as on CI: `scripts/check-jobs.sh`; about 7 min here), then `check-timed` alone (`scale`,
  `app-timing`, `wasm-timing`). Anything that times itself against a budget belongs in the second
  pass: a TypeScript budget in a `*.timing.test.ts` file, a Rust one in a `scale_` benchmark.
  `make coverage` runs scripts/coverage.sh (build once, 8 test programs at a time; COVERAGE_JOBS);
  `make app-e2e-web` runs 6 journeys at a time (E2E_WEB_WORKERS), the frame-timing ones alone after.

- `uv`/`uvx` is not installed globally in the container; it comes from `mise.toml`.
- MinIO images are no longer published (`docker pull minio/minio` is denied). Use SeaweedFS.
- `discipline review answer N` renumbers the open questions after each answer: closing several in a
  loop over N closes the wrong ones. Answer `1` each time and pick the reason by the question's title
  (2026-11-27: 23 records got another question's reason and were corrected in history.jsonl).
- After renaming a crate or binary (2026-11-27: vaultd to the server's next name; 2026-11-29: to allmend-server), coverage reports the old
  instrumented binaries too and the floor fails: delete `target/llvm-cov-target` and
  `target/coverage-app/llvm-cov-target` once.
