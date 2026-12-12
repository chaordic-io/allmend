---
title: The update key is given to one signing job in a tag-only environment
date: 2026-12-11
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [release, updates]     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.168]            # the docs/SPEC.md section(s)
tests: [app/scripts/updateManifest.test.ts, app/scripts/startsEverywhere.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/auto-update.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The review loop (dependencies lens, E6), 2026-12-11: release.yml gave `TAURI_SIGNING_PRIVATE_KEY`
and its password to `npx tauri build`, which runs npm scripts, vite plugins, about a thousand
crates' build scripts and proc macros and the sidecar build. Any compromised dependency could have
read the key and signed updates every installed app trusts; a leaked key can't be rotated except
through an update signed with it. The key was only there because `createUpdaterArtifacts` was on,
and the next step threw the bundler's signatures away and signed again with `--app-version`. The
secrets were plain repository secrets, and the workflow has `workflow_dispatch`, so a modified
release.yml dispatched on any branch could read them. A second finding: the publish job, the only
one that can write, installed the whole mise toolchain from a tool cache check.yml's jobs share.

## Decision

- The desktop job builds without `createUpdaterArtifacts` and without the key. The Mac app's
  update file (`.app.tar.gz`, the app at its top, as the bundler made it) is made on the Mac runner
  with `tar -czf` from the built `.app`; the AppImage and msi are update files as they are.
- A `sign` job, only for a `v*` tag push, needs the desktop job, downloads its artifacts, installs
  node alone (mise `install_args: node`) and the locked node_modules (no install scripts), and runs
  only `tauri signer sign --app-version` on the three update files. It is the only place the key
  appears, and it runs in the GitHub Environment `release`. It uploads the `.sig` files as the
  artifact `update-signatures`, which the publish job adds to the release beside the bundles.
- The owner moves the two secrets from the repository into the `release` environment and limits
  the environment's deployments to `v*` tags, so neither a dispatched run nor a branch can read the
  key (a repository setting the workflow can't make itself).
- Every mise-action step in release.yml runs with `cache: false`; the publish job installs node
  alone.

## Alternatives turned down

- Keeping the key in the build step: every build-time dependency could read it (the trigger).
- Signing in each desktop matrix job after the build, without the key in the build step: the key
  would still be on runners that just ran all of the build's third-party code, in the same job.
- A `cache_key_prefix` instead of `cache: false`: a cache only release.yml writes would still be
  written by jobs that run third-party build code; the release runs seldom, so no cache costs little.
