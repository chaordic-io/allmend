---
title: 'The first release presents the local app; the sync server is listed as in the repository, not in the release'
date: 2026-11-30
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [docs, release]                     # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---
## Trigger

Product owner, 2026-11-30, reading the README: "The readme implies the sync server already exists?!"
`allmend-server` is built (phase 2) and the CLI syncs with it, but the desktop and web apps can't
(app sync is after the first release; the owner's stop point is before it). The README listed the
server under "What's in the first release".

## Decision

Asked how the README should treat the server, the owner chose "Move it out of the release list":
"What's in the first release" lists the desktop app, the CLI, MCP and the web build. The server is
named in a short "Also in the repository, not part of the first release" note (CLI-only sync today;
part of a release with app sync), the self-hosting section is headed "early, not part of the first
release", and the MCP line says remote `/mcp` belongs to the server, not the first release.

## Alternatives turned down

- Keep it in the release list, labelled "preview: CLI only": still reads as a headline feature.
- Remove every mention until app sync ships: hides code that is in the repository and documented in
  deploy/README.md.

## Where

README.md ("What's in the first release", "Also in the repository…", MCP, "Self-hosting"). The
publishing pass's README pitch follows this.
