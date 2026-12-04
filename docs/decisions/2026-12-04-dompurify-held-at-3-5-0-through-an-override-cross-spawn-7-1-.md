---
title: DOMPurify held at 3.5.0 through an override; cross-spawn 7.1 waits
date: 2026-12-04
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [supply-chain]         # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

`make app-audit` (`npm audit --omit=dev`, part of `make check`) failed on 2026-12-04 on
GHSA-hrxw-jjj6-2g2j (high): DOMPurify below 3.5.0 lets a nested `<form>` reassemble a template
expression under `SAFE_FOR_TEMPLATES`. DOMPurify reaches the app only through mermaid 12.3.0, which
asks for `^3.4.17` and had 3.4.18 locked. The full `npm audit` also lists GHSA-ghv9-86vm-4v8m and
GHSA-m6qr-m48x-3xhh (critical) in cross-spawn 7.0.6, which only eslint uses (a dev dependency, so
outside the gate's audit).

## Decision

- `app/package.json` `overrides` pins `dompurify` to 3.5.0 (released 2026-11-22, 12 days old), the
  first fixed release. The override keeps the pin out of mermaid's range so a lockfile refresh cannot
  slide back to 3.4.x. When mermaid itself requires 3.5 or later, the override is removed.
- cross-spawn stays at 7.0.6 for now. Every fixed release (7.1.0 to 7.1.2) is 6 days old, the
  advisories concern spawning batch files on Windows, and it runs only inside eslint on the
  developers' and CI's Linux machines. It moves to 7.1.x by an override once a release is about two
  weeks old (from 2026-12-12), following the wait-for-some-days rule of
  2026-11-28-find-in-note-uses-codemirror-search-with-a-bar-of-our-own.

## Alternatives turned down

- DOMPurify 3.5.1: two days old; 3.5.0 already has the fix.
- `npm audit fix`: it would also move cross-spawn to a six-day-old release.
- Raising mermaid: no mermaid release requires DOMPurify 3.5 yet.
