---
title: Clients keep vaults as real folders on local disk
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [platform]
spec: ["3.4"]
tests: []
superseded-by:
---

## Trigger

"Local disk should be the thing for desktops and mobiles, such that we can point something like Claude Code at a folder. As for 1) lets use something we can test locally via docker. 2) yes, web client, desktop or mobile is just a choice of how to interact." (product owner, 2026-11-25)

## Decision

- On desktop and mobile, a vault's working copy is a plain folder of markdown on the device's local disk. Any tool can work on it directly, for example Claude Code pointed at the folder.
  - **Desktop:** a folder the user picks.
  - **iOS:** the app's Documents folder, visible and editable in the Files app **(verify)**.
  - **Android:** a folder the user picks through the Storage Access Framework, so other apps can reach it **(verify)**.
- **Web:** in browsers with the File System Access API (Chromium-based), a folder the user picks; elsewhere, OPFS, the browser's private storage **(verify)**.
- Sync state and the index stay beside the files, in `.vault/local/` or the app's data directory, and never replace the files.
- On the server, vault data lives in the object store (docs/decisions/2026-11-25-object-storage-is-the-authoritative-store-for-vault-data-the.md).

## Alternatives turned down

- **Files hidden in the app's private container on mobile:** agents and other apps could not reach them
