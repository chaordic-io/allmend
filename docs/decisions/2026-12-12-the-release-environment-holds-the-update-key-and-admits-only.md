---
title: The release environment holds the update key and admits only version tags
date: 2026-12-12
kind: technical              # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [release, updates]     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.168]            # the docs/SPEC.md section(s)
tests: [app/scripts/updateManifest.test.ts] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: general#a1             # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The review loop's security question docs/assumptions/general.md#a1 (E6): only the owner could finish
the hardening of the update signing key in GitHub's settings. The owner, 2026-12-12: "I have created
the secrets in an environment called release", then, asked whether the environment admits only `v*`
tags and no repository-level copies of the secrets remain: "It is now."

## Decision

The GitHub environment `release` of the repository holds `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, admits deployments from `v*` tags only, and the repository has
no repository-level copies of them. With release.yml's `sign` job (decision
2026-12-11-the-update-key-is-given-to-one-signing-job-in-a-tag-only-env), only a version tag's
signing job can read the key. The key is the one generated on 2026-12-11, kept in the git-ignored
`allmend-private/update-key/`; its public half is in tauri.conf.json. The
steps: docs/update-signing-key.md. The settings live in GitHub and can't be tested from the repo;
the test pins the job's `environment: release` and tag condition.

## Alternatives turned down

- The secrets at repository level: any workflow on any branch, including a modified one, could
  read the key, and a leaked key can't be replaced without stranding installed apps.
