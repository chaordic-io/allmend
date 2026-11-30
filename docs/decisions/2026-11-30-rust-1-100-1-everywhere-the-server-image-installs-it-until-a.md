---
title: Rust 1.100.1 everywhere; the server image installs it until an official image exists
date: 2026-11-30
kind: technical              # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [tooling]              # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: [make check, make smoke]   # the gate builds with it; smoke builds the server image
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Setting up the session on a new computer (2026-11-30), the gate failed in clippy: "can't find crate
for `core`" for `wasm32-unknown-unknown`. The machine's global mise config (`rust = "latest"`) had set
`RUSTUP_TOOLCHAIN=1.100.1` in a shell started before `mise.toml` was trusted, which overrides
`rust-toolchain.toml` (1.100.0 and its targets). Told this, the product owner said: "Let's update to
1.100.1 then."

## Decision

The pinned Rust is 1.100.1 (released 2026-11-27, a patch release of 1.100) in `rust-toolchain.toml`
and `mise.toml`, with `mise.lock` refreshed; CI follows through mise. `rust-version` in Cargo.toml
stays "1.100" (the minimum, not the pin).

Docker Hub has no official `rust:1.100.1` image yet, so `deploy/allmend-server/Dockerfile` keeps the
digest-pinned `rust:1.100.0-slim-bookworm` base, installs 1.100.1 with `rustup toolchain install
1.100.1 --profile minimal` (rustup checks the download against the channel manifest), sets
`RUSTUP_TOOLCHAIN=1.100.1` and asserts `rustc 1.100.1`. When `rust:1.100.1-slim-bookworm` is
published, the base moves to it by digest and the install goes.

## Alternatives turned down

- Stay on 1.100.0 and fix only this machine's environment: the owner chose the upgrade.
- Keep the server image on 1.100.0 until the official image exists: the server would be built with
  another compiler than the one the gate checked (one pin, one source of truth, E2).
- Wait for the official image before upgrading anything: blocks the work for a packaging delay.

## Conventions taken during the build

- Agent: the Dockerfile route (install in the 1.100.0 image) was chosen without asking; technical,
  reversible and invisible to users.
