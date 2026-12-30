---
title: 'CI''s macOS checks share one runner'
date: 2026-12-30
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [desktop]              # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

On 2026-12-30 every `check` run on main went red without a failing check: the three macOS jobs
(`pdf-macos`, `smoke-test-macos`, `desktop (macos-15)`) were cancelled before a step ran, with
GitHub's "The job was not acquired by Runner of type hosted even after multiple attempts" and "Due
to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times".
The product owner, asked whether to merge them into one job: "yes".

## Decision

`.github/workflows/check.yml` has one `macos` job on `macos-15` that runs, in order, the
self-hosting smoke's own test (`deploy/smoke.test.sh`), the PDF helper test (`cargo test -p
vault-cli --test pdf`) and the desktop shell build (`make app-build`). Each step after the first
runs unless the run was cancelled (`!cancelled()`), so one failure still reports the others. The
`desktop` matrix keeps Linux and Windows. CI needs one macOS runner per run instead of three; the
checks run one after another, so the job takes longer than the slowest of the three did.

## Alternatives turned down

- Waiting for capacity and re-running: costs nothing, but every run stays exposed three times over.
- Another macOS image (`macos-14`): perhaps another pool, but it changes the system we test on.
- GitHub's paid larger macOS runners: their own capacity, but a cost; not chosen for now.
