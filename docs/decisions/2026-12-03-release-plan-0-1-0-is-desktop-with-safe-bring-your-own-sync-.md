---
title: 'Release plan: 0.1.0 is desktop with safe bring-your-own sync; 0.2.0 brings Android, iOS and iPadOS with app sync'
date: 2026-12-03
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [release, sync]        # one or two of the spec's areas, e.g. invoicing
spec: ["7"]                  # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by: 2026-12-26-0-2-0-is-app-sync-and-the-web-app-mobile-is-0-3-0.md   # its 0.2.0 part; 0.1.0 stands
---

## Trigger

The product owner asked: "app sync, does it have any value before we have mobile builds of our
apps? Should this take precedent over app sync? What do you think? For desktop only, sync is
achievable with git, dropbox etc." (2026-12-03). The agent recommended releasing the desktop app
first and making file-sync tools safe, because app sync's value before mobile is mostly agents on a
server, the web app and teams, while mobile needs sync to be useful. The owner: "Can weadd "make
your own sync" safe to the backlog? Write a proposal for it. I think this also goes to 0.1.0 - then
after this, we do Android, iOS + iPadOS, and sync as the next big 0.2.0 batch."

## Decision

- **0.1.0** is the desktop app (Linux, macOS, Windows), local only. It includes everything queued
  before app sync, the "starts everywhere" work (docs/proposals/starts-everywhere.md) and "bring
  your own sync, made safe" (docs/proposals/bring-your-own-sync.md): Dropbox, Syncthing, iCloud
  Drive, OneDrive and git can carry a vault between computers without losing an edit.
- **0.2.0** is one batch: the Android app, the iOS and iPadOS app, and app sync
  (docs/proposals/app-sync.md). App sync is not built before the mobile apps; they ship together.
- The stop point before app sync stays. After 0.1.0's queue, the 0.2.0 batch starts only when the
  owner says so.

## Alternatives turned down

- **App sync next, before the mobile apps** (the earlier order): it adds little for one person on
  desktop that file-sync tools don't already give, so it waits for the apps that need it.
- **Mobile apps on file-sync tools (iCloud Drive or Dropbox folders) instead of app sync:** turned
  down. The write lock doesn't reach across devices, and iOS limits which folders an app may open,
  so mobile comes with app sync.
- **Releasing without making file-sync tools safe:** people with two computers would use them
  anyway, and synced per-machine state (the write lock's folder, history) could stall writes or
  produce stray conflict copies that look like notes.
