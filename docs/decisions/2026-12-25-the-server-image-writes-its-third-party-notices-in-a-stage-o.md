---
title: The server image writes its third-party notices in a stage of its own
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server, deploy]       # one or two of the spec's areas, e.g. invoicing
spec: ["3.8"]                # the docs/SPEC.md section(s)
tests: [app/scripts/notices.test.ts, deploy/smoke.test.sh, "make notices-check", "make smoke"]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/29            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner's answer to docs/assumptions/app-sync.md#a64 (2026-12-25, decision
2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-): "Generate
THIRD-PARTY-NOTICES.txt in the image build with cargo-about and app/scripts/notices.ts, as the
desktop bundles do (R-3.6.145)". The image distributes the npm code bundled into `app/dist` and
the server's crates, and carried only `LICENSE` and `NOTICE`. How to build it is this decision.

## Decision

- **One script, two shipments.** `app/scripts/notices.ts` takes `--for bundle|image` (default
  `bundle`). `image` lists `IMAGE_PROGRAMS` (the `allmend-server` crate natively, `vault-wasm` and
  `pdf-wasm` for wasm32) over the same two npm lockfiles, with the same render and the same check
  against `cargo tree` and the lockfiles; it writes only where `--out` says.
- **The image's platforms** are `IMAGE_TARGETS` in `notices.ts`: `x86_64-unknown-linux-gnu` and
  `aarch64-unknown-linux-gnu`, the platforms of the distroless base, so one file holds for an image
  built on either. They are not in `about.toml`, whose `targets` are the bundles'
  (`--target` overrides them per run).
- **A `notices` stage in the Dockerfile**, on the same pinned Rust image as the build stages: it
  installs cargo-about from crates.io with `--locked` at the version `mise.toml` pins (as the
  `wasm` stage installs wasm-bindgen's CLI), copies Node's binary and the installed `node_modules`
  of both lockfiles from the `web` stage, and runs `node scripts/notices.ts --for image --out
  /out/THIRD-PARTY-NOTICES.txt`. The runtime copies the file to `/usr/share/doc/allmend-server/`
  beside `LICENSE` and `NOTICE`.
- **Checked three ways:** `make notices-check` runs the image's check after the bundles' in the
  gate; `deploy/smoke.sh` copies the file out of the image and fails when it is missing or lists
  no server crate (tokio) or no web app package (react); `notices.test.ts` pins the Dockerfile's
  programs, its cargo-about version and the copy to the code.

## Alternatives turned down

- **cargo-about in the Rust stage, its JSON passed to the Node stage** (`notices.ts` reading
  pre-made cargo-about and `cargo tree` output): a second input path through the script for the
  image alone, and the check would no longer run `cargo tree` itself.
- **Rust and cargo-about copied into the Node image:** the toolchain is far larger than Node's one
  binary, and the Rust image already has the glibc and libstdc++ Node needs.
- **Downloading cargo-about's release binary** (as mise does): the slim image has no curl, and the
  release's checksums would have to be kept in the Dockerfile as well as in `mise.lock`; building
  it from crates.io with its lockfile follows the `wasm` stage's precedent.
- **Only the npm packages** (the question's main point): the image also distributes the server's
  and the modules' crates, which the owner's answer names too.
- **One file for bundles and image:** they ship different programs; each lists what it ships.
