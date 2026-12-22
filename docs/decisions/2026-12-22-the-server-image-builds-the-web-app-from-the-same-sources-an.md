---
title: The server image builds the web app from the same sources and the compose file serves it at /
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server, deploy]       # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.19]             # the docs/SPEC.md section(s)
tests: [deploy/smoke.sh]     # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/08            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Step 10 of the accepted app-sync proposal (task app-sync/08): "smoke additions (served web, cookie
round, agent on server)", and §3.13 "`allmend-server` serves the web build as static assets at `/`".
The web app syncs only with the server that serves it (§Q2 (a), owner 2026-12-19), so a self-hosted
server is only useful to a phone or a browser when its image carries the web app.

## Decision

- `deploy/allmend-server/Dockerfile` gets two build stages beside the server's: `wasm` (the Rust
  image as the server's, with the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.130,
  the version mise.toml pins, installed with `cargo install --locked`) builds `vault-wasm` and
  `pdf-wasm` as `make wasm` does; `web` (Node 26.13.1 as mise.toml pins it, on Debian 12, pinned by
  its index digest) runs `npm ci` for `crates/vault-wasm/js` and `app`, then `npm run build`. The
  runtime image copies `app/dist` to `/usr/share/allmend-server/web`.
- `deploy/compose.yml` sets `[web] dir = "/usr/share/allmend-server/web"`, so the self-hosted stack
  serves the web app at `/`; `deploy/allmend-server.toml` shows the same key.
- `make smoke` checks it on the built image: `/` is the app's `index.html` with
  `X-Frame-Options: DENY`, its entry script, the web core's module and its WebAssembly (served as
  `application/wasm`); then a cookie sign-in (`HttpOnly; Secure; SameSite=Strict`, no token in the
  body), a change by cookie without `X-Allmend-Client` refused 403, one sync round by cookie (blob,
  push, pull) that the laptop's device token sees, logout and the cookie refused after it; then an
  agent token's MCP session on `/mcp` that claims and completes a task, which the laptop pulls done
  and attributed to `agent:<name>`.

## Alternatives turned down

- **Copy a web build made on the host into the image** (`make image` building `app/dist` first and
  adding it to the build context): `docker build -f deploy/allmend-server/Dockerfile .` from a clean
  checkout (deploy/README.md) would then make an image without the app, or one with whatever stale
  `dist/` the host had; the image would no longer be built from its sources alone.
- **A second image for the web files** (a static file server beside `allmend-server`): the cookie
  needs the app and the API on one origin (R-3.8.17), so a second image means a routing proxy in
  every deployment; `[web] dir` already serves the files from the server itself.
- **wasm-bindgen's release binary through `ADD --checksum`** (the checksums are in mise.lock):
  faster, but one binary per CPU, so a multi-arch build needs a per-architecture switch that a
  Dockerfile `ADD` can't express; `cargo install --locked` builds for whatever the builder runs on,
  each crate checked against crates.io's index.

## Conventions taken during the build

- The web build in the image is not served unless the config names it: the example config and the
  compose file both do, and an operator's own config without `[web]` serves nothing at `/`
  (R-3.8.19).
- The image carries the web app's code without a third-party notices file for its npm packages, as
  it carries the server binary today with only LICENSE and NOTICE (listed as an assumption for the
  owner; the desktop bundles' THIRD-PARTY-NOTICES.txt, R-3.6.145, is made with cargo-about, which
  the image build does not have).
