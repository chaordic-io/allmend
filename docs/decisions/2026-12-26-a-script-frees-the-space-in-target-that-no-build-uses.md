---
title: A script frees the space in target that no build uses
date: 2026-12-26
kind: technical              # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [build]                # one or two of the spec's areas, e.g. invoicing
spec: []
tests: [scripts/clean-target.test.sh]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-26: "our target directory seems to fill up with a lot of cruft that we
are no longer using? IF so, can we create a cleanup script that deletes files no longer used."
target/ was 284 GB: 204 GB in target/debug (150 GB of build units, 52 GB of incremental caches),
four more cargo target folders the gate builds into, an old target/llvm-cov-target (21 GB, last
written 2026-12-13, before coverage moved to target/coverage), and 1410 coverage files from one
run on 2026-12-22 directly in target/ (2 GB).

## Decision

`scripts/clean-target.sh` (`make clean-stale [DAYS=N]`, `--dry-run`) deletes, each whole, what no
build read or wrote in N days (default 1; the owner, on the first default of 7: "anything you are not
actively using at the moment can go", so it runs after a verified point, which reads everything
a command of ours uses): a cargo unit (`build/<crate>/<hash>/`, cargo 1.100's
build-dir layout, judged by its fingerprint, which every build reads), an incremental cache, a
folder directly in target/ (except tools/ and e2e-locales/, made once by the Makefile), and
*.profraw older than a day in target/ and the repository root. Use is judged by files' access and
change times only, as listing a folder sets its own. `--all` deletes everything in target/ but tools/ and e2e-locales/, for a cold start. It refuses
while cargo or rustc runs. Nothing
in target/ is a source of truth, so the worst a deletion costs is a rebuild.

## Alternatives turned down

- `cargo clean` as the only cleanup: deletes the units every build still uses too, so each of the
  gate's five target folders builds from scratch; kept as `--all`, chosen on purpose.
- cargo-sweep: a new tool to pin and trust for what a short script does; and it predates cargo's
  new build-dir layout.
- Keeping only the newest hash per crate: several hashes of one crate are in use at once (test,
  check and build, different features), so it would rebuild them on every run.
