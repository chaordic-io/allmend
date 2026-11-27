---
title: 'Gate tools are installed locked: jscpd from app''s lockfile, discipline by commit, mise.lock checksums'
date: 2026-11-26
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [supply-chain]         # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: [make dup, make discipline-check, crates/vaultd/tests/db/cases/process.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review run 2, dependencies findings 1 to 7 (E6): jscpd ran through `npx --yes` with no lockfile
and install scripts allowed; the `discipline` tool came from a movable git tag with unlocked
Python dependencies; `npm ci` in `crates/vault-wasm/js` ran install scripts; mise and the
wasm-bindgen download were not checksum-verified; the CI checkouts kept the token in
`.git/config`; vault-core and vaultd linked two `toml` majors of our own choosing; the vaultd image
carried a full busybox (shell, wget) only for its health check.

## Decision

- jscpd is an exact devDependency of `app/` (`app/package-lock.json`, installed by `npm ci` under
  `app/.npmrc`'s `ignore-scripts`); the Makefile runs `app/node_modules/.bin/jscpd`.
- `discipline` is fetched by the commit `v0.5.0` points to (`ab52c4d…`), with
  `uvx --exclude-newer 2026-11-26T00:00:00Z`, so its Python dependencies resolve the same way each run.
- `crates/vault-wasm/js/.npmrc` has the same settings as `app/.npmrc`; its manifests belong to the
  `dependencies` review unit.
- mise-action is given the mise version (2026.11.14); `mise.lock` (lockfile = true) records the
  checksum of every tool for linux-x64, macos-arm64 and windows-x64; wasm-bindgen comes through the
  `github:` backend, which records its checksum and GitHub attestation (the `ubi:` backend recorded none).
- Both checkouts in `check.yml` set `persist-credentials: false`.
- `toml` is one workspace dependency (1.2.3) for vault-core and vaultd.
- The image's health check is `vaultd healthcheck [--path /readyz]`: vaultd asks itself over
  loopback on its `listen` port; busybox is gone from the image.

## Alternatives turned down

- Running jscpd with `npm_config_ignore_scripts=true` only: still unlocked transitive versions.
- `cargo:wasm-bindgen-cli` with `--locked`: builds from source on every CI run (slow).
- `locked = true` in mise.toml: it also refuses a developer's global tools that are not in the
  project's lockfile.
- A single-purpose probe binary next to vaultd: one more artefact to build and pin, where vaultd
  already speaks HTTP.
- Setting mise-action's `sha256`: the same step runs on Linux, macOS and Windows, which download
  different binaries.
