---
title: 'The phone uses the web app until the native apps; the web app syncs with the server that serves it'
date: 2026-12-19
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s): written in app-sync's build steps
tests: []                    # the tests that pin it: app-sync §5
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/app-sync.md
---

## Trigger

The Apple developer enrolment is delayed. The product owner, 2026-12-19: "I'm thinking the web
client + sync can carry the gap for now, what do you think? Also, if the UI carries over from webapp
in mobile mode to mobile app eventually, testing will be easier. What do you think? I'm thinking
rather than configuring a web client to connect ot sync, it should probably be tied to the sync
server on the same domain it is running on. Does this make sense?" Then: "And I presume webapp +
sync server is natively multi-user this way? Yes update the proposal."

## Decision

- **The phone first reaches the vault through the web app**, served by the sync server and
  installed to the home screen, until the App Store and Play builds (app-sync §3.19). Its phone
  layout (06 "Mobile specifics" but widgets and reminders) is built and tested in the browser,
  with Playwright's phone profiles; the native apps (phase 3) show the same UI.
- **The web app syncs only with the server that serves it**, signed in by an HttpOnly cookie
  (app-sync §Q2 (a)). There is no server address to configure, no token in browser storage, and
  the app's `connect-src` stays its own origin. One web app talks to one server.
- **The desktop and the web are built together** (app-sync §Q13 (b)): a phone on the web is only
  useful with the desktop's vault on the same server. The order is in app-sync §6.
- **Multi-user** comes from the server as built: accounts, devices, vaults shared by invite as
  editor or viewer, every query scoped by vault and role (R-3.8). Inviting and managing members in
  the app stays with sharing (phase 4, app-sync §Q11, open).

- **The web app installs and works offline** (a PWA: manifest, service worker, persistent
  storage). The owner, same day: "PWA should exist, yes."
- **Phones get a bottom bar**, not only the drawer behind a menu button (R-3.6.11 changes in the
  build); **tablets keep the desktop layout**; the line is 768 px wide. Widgets and reminders are
  out of this round. The owner: "Widgets and reminders out of scope, but we should consider mobile
  specific UI, for instance a lower navbar, rather than just a simple hamburger bar in mobile mode.
  on tablet, we should probably just retain mostly the desktop layout." What the bar holds is
  app-sync §Q26 (open).
- **Every first-sync order is designed** (app-sync §3.2a), the owner: "We should also consider all
  the first sync-orders: desktop exists, sets up sync. Web is wiped, gets resync etc."
- **The owner's server runs on a home server over Tailscale**, HTTPS through Tailscale's
  certificate, then the SaaS on a subdomain of allmend.app (app-sync §3.20). The owner: "I will
  probably run the server on my homeserver with Tailscale for now. Then next step is a subdomain on
  allmend.app with SaaS."

## Alternatives turned down

- **Wait for the native apps:** the phone would stay without the vault for as long as Apple takes.
- **Desktop first, then the web** (§Q13 (a), the earlier recommendation): the phone would wait
  for the desktop steps.
- **A web app that is configured with a server address and keeps a token** (§Q2 (b)): any server
  from any web app, but a token readable by scripts, cross-origin requests and an address to type.
- **A separate mobile UI for the web:** two UIs to test, and the native apps would carry neither.
- **The drawer alone on phones** (R-3.6.11 as built): every place two taps away, the menu out of
  thumb reach.
- **A tablet layout of its own:** the desktop layout fits a tablet's width.
