---
title: One command sets up and starts a self-hosted server
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: [docs/spec/05-server.md "Deployment"]
tests: [deploy/self-host.test.sh]
superseded-by:               # set later: the file of the decision that replaced it
from:
---

## Trigger

The product owner, 2026-12-26, on running sync on a personal server: "Allow init and setup of
whatever we need, including building local images, setting up env files etc, in a single command?
Allow setting of port (8080, 8081 are taken on this machine)". Until then self-hosting took three
steps by hand (copy and fill in `deploy/.env`, `make image`, `docker compose up`).

## Decision

`deploy/self-host.sh` (also `make self-host PORT=N`) sets up and starts the compose setup from a
checkout: it writes `deploy/.env` from the example the first time, with random S3 keys (16 and 32
bytes, the file readable by its owner only), builds `allmend-server:local` as `make image` does,
runs `docker compose up -d` and waits for `/readyz`. Options: `--port` (default 8080),
`--public-url` (default `http://localhost:<port>`, following the port while it is this computer's
own address), `--bind`, `--signup`, `--no-build`; `status` and `stop`. A later run keeps the keys
and changes only what its arguments name. A port another program holds is refused before anything
is built or started. The compose file, its volumes and the manual steps are unchanged.

## Alternatives turned down

- Bind mounts to a folder the user chooses instead of the named volumes: with rootless Podman the
  server's user (65532) maps to a host uid that can't write a folder the user owns, so it would
  fail on exactly the setup this was asked for; the volumes are on the computer's disk already. Later the
  same day the owner asked for it as an option, with the ownership solved in a container:
  `2026-12-26-self-hosted-server-data-can-live-in-a-folder-the-owner-choos.md`.
- Publishing an image so no build is needed: a release decision for the owner, not part of this.

## Conventions taken during the build

- Docker by default, `ALLMEND_DOCKER=podman` for a computer with only the `podman` command.
- The script is bash, runnable by macOS's bash 3.2, like the other deploy scripts.
