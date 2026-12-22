---
title: 'The web app''s server side: a session cookie with a client header, client error reports, and the web build served from a folder'
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.17, R-3.8.18, R-3.8.19]
tests: [crates/allmend-server/tests/db/cases/web.rs, crates/allmend-server/src/token.rs, crates/allmend-server/src/http/client_errors.rs, crates/allmend-server/src/config.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/app-sync.md
---

## Trigger

Step 3 of the accepted app-sync proposal: "Server: `POST /client-errors` (log, metric, limit); the
cookie session with its CSRF header; static web assets at `/`; isolation tests". The owner chose
the cookie on the serving server's origin (§Q2 (a), 2026-12-19: "it should probably be tied to the
sync server on the same domain it is running on") and started the build on 2026-12-21.

## Decision

- **Session cookie (R-3.8.17):** `POST /auth/login` with `"session": "cookie"` sets
  `allmend_session=<device token>; Path=/; Max-Age=400 days; HttpOnly; Secure; SameSite=Strict` and
  leaves the token out of the body. The cookie is read in the one function every REST caller is
  authenticated through, after `Authorization` (a bearer token wins). It holds a device token only.
  Any method but GET, HEAD and OPTIONS signed in by it needs `X-Allmend-Client: web`, else 403
  `client_header_required`. Logout clears it. `/mcp` takes no cookie.
- **Client errors (R-3.8.18):** a device-signed-in route; identifiers checked against a short
  character set and `platform` against six values, so the metric's labels stay bounded; `detail`
  loses control characters and is cut to 2,000 characters; limited per device, burst 20 then 10 a
  minute, configurable as `[limits] client_errors`.
- **Web files (R-3.8.19):** `[web] dir`, checked at start for `index.html`; served by tower-http's
  `ServeDir` (its `fs` feature) as the router's fallback for GET and HEAD, with
  `frame-ancestors 'none'`, `X-Frame-Options`, `nosniff` and `no-referrer`. The build's CSP stays in
  its `<meta>` tag, where it already says `connect-src 'self'`.

## Alternatives turned down

- **The session id as its own server-side record** instead of a device token: a second kind of
  session to store, list and revoke, when a device token already is one (it shows in Devices and is
  revoked there).
- **Max-Age shorter than 400 days, or a session cookie without one:** the web app is meant to stay
  signed in like the desktop app; a browser that closes would sign the user out each time. Revoking
  the device ends it at once.
- **A CSRF token** (double-submit or synchronizer) instead of a fixed header: with
  `SameSite=Strict` and a custom header, which no cross-site form or link can send and which a
  cross-origin `fetch` can only send after a CORS preflight this server never allows for these
  routes, a token adds state for no gain.
- **Our own static file handler:** path traversal and percent-decoding are easy to get wrong;
  `ServeDir` is maintained with the tower-http we already use (E6). It adds `http-range-header` and
  `mime_guess` to the tree, checked by `cargo deny`.
- **The CSP as a header from the server:** the build already carries it in a `<meta>` tag, which
  also covers the desktop and the preview server; only `frame-ancestors` can't be a `<meta>`, so
  only that is a header.

## Conventions taken during the build

- The cookie is `Secure` always: browsers accept it on `http://localhost`, and the web app needs a
  secure context anyway (service worker, OPFS; proposal §3.20).
- The web image (deploy) and the smoke run's served web build come with step 10.

## Notes

- **2026-12-22 (task app-sync/18; found by task app-sync/08):** the convention above is wrong for
  WebKit. Playwright's WebKit keeps no `Secure` cookie from `http://127.0.0.1`, and Safari keeps none
  over plain `http://`, not even from `localhost`: every web journey on WebKit failed at the first
  request after sign-in. Chromium does keep it. The cookie stays `Secure` always; the web app is
  served over HTTPS wherever it is used, the journeys with a self-signed certificate for 127.0.0.1
  (decision 2026-12-22-app-sync-s-journeys-are-one-set-for-the-desktop-and-the-web-; deploy/README.md).
