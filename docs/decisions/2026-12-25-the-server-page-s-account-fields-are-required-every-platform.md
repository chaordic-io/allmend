---
title: 'The Server page''s account fields are required: every platform reports the operator and disabled flags, the user id and the storage limit'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.175]
tests: [app/src/platform/accounts.test.ts, app/src/shell/settings/ServerPanel.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/assumptions/app-sync.md#a222 # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The review loop's simplicity lens (unit app-ui-core) found, after tasks app-sync/33, 34 and 41,
that `ServerPage.userId`, `ServerAccount.operator`/`disabled` (app/src/platform/accounts.ts) and
`ServerInfo.storagePerAccount` are optional, though the web and desktop adapters now always set
them. It raised docs/assumptions/app-sync.md#a222, which held task app-sync/43. This is a technical
choice users never see, so the main session decided it.

## Decision

The fields are required. Every platform adapter reports each account's `operator` and `disabled`
flags and the page's `userId`. `storagePerAccount` is always present, `null` where the server sets
no storage limit. The guard for a platform that doesn't say who runs the server goes, and with it
the test 'offers no role change where the platform doesn't say who runs the server', which pins a
state no platform can produce any more (this decision is the citation the test's removal needs).

## Alternatives turned down

- Keep them optional, with the guard and its test: a state no producer reaches, kept only for a
  platform that doesn't exist.
