---
title: Self-hosted server data can live in a folder the owner chooses
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: [docs/spec/05-server.md "Deployment"]
tests: [deploy/self-host.test.sh]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-26, asked where the default deploy keeps the vaults on disk. The answer
was "in two named volumes, where the container engine puts them" (rootless Podman:
`~/.local/share/containers/storage/volumes/`). Asked whether `deploy/self-host.sh` should take a
`--data-dir` option, they answered "yes". This revisits an alternative turned down in
`2026-12-26-one-command-sets-up-and-starts-a-self-hosted-server.md`.

## Decision

`deploy/self-host.sh --data-dir DIR` keeps the server's data in `DIR` instead of the compose
project's volumes. `DIR/seaweedfs` holds the vault store and `DIR/server` the account database.
The script stores the folder as `ALLMEND_DATA_DIR` in the env file, so later runs, `status` and
`stop` keep using it, and it adds `deploy/compose.data-dir.yml` on top of `compose.yml`. That file
mounts the two subfolders where the volumes were mounted (with `z` for SELinux hosts), and can be
used by hand the same way.

The earlier objection was ownership: the server runs as uid 65532, which rootless Podman maps to
one of the user's sub-uids, so a folder the user owns isn't writable by it. The script settles
that by handing `DIR/server` to 65532 from inside a container (the SeaweedFS image, as root),
where the engine's own mapping applies. SeaweedFS takes over its own folder when it starts. A real
run on rootless Podman 5.7 was ready in 4 s, wrote `accounts.db` as 65532, and came back ready
after a restart; no named volumes were made.

Refused, so no data is ever left behind or hidden:
- moving to another folder while the old one holds anything (moving it is the owner's step);
- a data folder while this project's volumes exist (they would sit beside an empty server);
- a vault folder (one with `.allmend`): the server's data is its own store, and a vault is
  attached from the desktop app;
- `/`, and paths with `:`, `$`, quotes or backslashes, which compose's mount syntax and the env
  file can't carry.

The folder holds SeaweedFS's own files, not markdown; on rootless Podman they belong to sub-uids,
so copying them for a backup goes through `podman unshare`.

Without the option nothing changes: the named volumes stay the default.

## Alternatives turned down

- Making the folder the default: the volumes work on every engine without any ownership step,
  and the owner asked for an option.
- Copying the volumes' data into the folder automatically on a switch: a data move is hard to
  undo and the owner's to do. The refusal says how.
- `podman unshare chown` or `sudo chown`: tied to one engine; the container works on Docker and
  Podman alike.
