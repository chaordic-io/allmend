---
title: A release tag is built only from a commit on main
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [release]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.168]            # the docs/SPEC.md section(s)
tests: [app/scripts/updateManifest.test.ts] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The review loop that ran inside the build loop of 2026-12-21 (supply-chain lens) found that
release.yml (on: push of a `v*` tag) builds, signs and drafts a release from whatever commit the tag
points at. check.yml runs on branch pushes only (product owner, 2026-12-14: "the check ran twice"),
so a tag on a commit main never had would be signed by a commit no gate saw. Its fixer added the
guard; the gate then failed because `app/scripts/updateManifest.test.ts` still pinned
`needs: [desktop]` on the signing job.

## Decision

release.yml has an `on-main` job: on a tag push it checks out every branch's history and fails
unless `git merge-base --is-ancestor "$GITHUB_SHA" origin/main`. The `sign` job needs
`[desktop, on-main]`, so nothing is signed or drafted from a commit that is not on main. This
matches the existing working rule that the release tag sits on main's last commit. The test pins
both the dependency and the check.

## Alternatives turned down

- Running the gate again on tag pushes: the owner turned that down on 2026-12-14 (it ran twice).
- Checking it only by hand before tagging: the release flow is unattended once the tag is pushed (E6).
