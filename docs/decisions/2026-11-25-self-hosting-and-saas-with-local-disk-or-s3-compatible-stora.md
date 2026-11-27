---
title: Self-hosting and SaaS, with local disk or S3-compatible storage
date: 2026-11-25
kind: product
decided-by: people
people: [product-owner]
area: [server]
spec: ["4"]
tests: []
superseded-by:
---

## Trigger

The product owner: "Hosting: not sure, I think we should allow both: self-hosting, as well as a SaaS where we host it for users. Using Local disk and/or S3 compatible stores as the backing storage (as a choice) is probably a decent starting point."

## Decision

- The sync server can be self-hosted, and is also offered as a SaaS run by us.
- The operator chooses the file storage: local disk or any S3-compatible store.
- A vault can also be used with no server at all (local-only).

## Alternatives turned down

- **SaaS only:** the product owner wants self-hosting to be possible
- **Self-host only:** the product owner wants a hosted offering too
