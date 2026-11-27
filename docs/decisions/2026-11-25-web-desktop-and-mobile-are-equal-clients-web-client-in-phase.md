---
title: Web, desktop and mobile are equal clients; web client in phase 2
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [platform]
spec: ["7"]
tests: []
superseded-by:
---

## Trigger

"Local disk should be the thing for desktops and mobiles, such that we can point something like Claude Code at a folder. As for 1) lets use something we can test locally via docker. 2) yes, web client, desktop or mobile is just a choice of how to interact." (product owner, 2026-11-25)

## Decision

Web, desktop and mobile clients are equal ways to work with the same vaults. None is primary, and all share the same features, apart from platform limits such as a browser without folder access. The web client is built in phase 2 (docs/proposals/sync-server.md step 6).

## Alternatives turned down

- **Web client later, with mobile:** the product owner wants it in phase 2
