---
title: 'The desktop app checks server certificates with its own rustls verifier: the OS trust store, or the one fingerprint the user accepted'
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, security]       # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.33]             # the docs/SPEC.md section(s)
tests: [app/src-tauri/tests/accounts.rs, app/src-tauri/src/accounts/tls.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/03            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Step 4 of the accepted app-sync proposal (§3.11, §4.5) and the owner's answer to §Q4 on
2026-12-19: "For self-signed SSL: have to warn and user needs to accept it". The fingerprint is
pinned per server, a different certificate warns again with both, and only a self-signed
certificate for the server's name and in date can be accepted (decision
2026-12-19-app-sync-sign-in-shared-with-the-cli-folders-linked-when-no-).

## Decision

- The app builds each server's `reqwest` client with a rustls `ClientConfig` of its own
  (`tls_backend_preconfigured`, aws-lc-rs as reqwest's) and a verifier
  (`app/src-tauri/src/accounts/tls.rs`):
  - with no fingerprint accepted for the server: the OS trust store (rustls-platform-verifier,
    what reqwest uses by default); a refusal is classified, never passed;
  - with one: only the certificate with that SHA-256 fingerprint, still checked for the
    server's name and its dates; any other certificate, an OS-trusted one included, is
    "changed" with both fingerprints.
- Self-signed means the server sent one certificate whose issuer is its subject. Its name is
  checked with webpki's `verify_is_valid_for_subject_name`, its dates by webpki with the
  certificate as its own trust anchor: webpki checks the dates before the basic constraints, so a
  certificate that calls itself a CA (as `openssl req -x509` makes them) still gets its dates
  checked, and its `CaUsedAsEndEntity` is ignored. The fixture `expired.pem` is such a
  certificate, and the test fails when the date check is taken out.
- The verifier records what it refused (self-signed, changed, expired, wrong name, unknown
  issuer, other) for the command to return with the fingerprint; the handshake fails with
  rustls' `ApplicationVerificationFailure`.
- No redirects, `https_only` unless the server is this device, and plain `http` only to
  `localhost`, `127.0.0.1` and `::1`.
- Accepting probes `/healthz` again and pins the fingerprint only when the certificate shown now
  is acceptable and has the fingerprint the user saw.

## Alternatives turned down

- The accepted certificate as an extra root (`reqwest::Certificate`, `tls_certs_merge`):
  webpki refuses a self-signed certificate that calls itself a CA as an end entity, so most
  `openssl`-made home-server certificates could not be accepted; it also needs the whole
  certificate kept, not its fingerprint, and lets that certificate vouch for others.
- `danger_accept_invalid_certs` and comparing the fingerprint after the connection: reqwest
  shows no peer certificate before the request is sent, so the password would go to whoever
  answered.
- Accepting any OS-trusted certificate even when one is pinned: the proposal (§3.11) makes the
  accepted one "the only certificate that server is trusted with" (built so, and listed as an
  assumption for the owner).

## Conventions taken during the build

- Fingerprints are 64 lowercase hex digits; an accepted one may be typed in upper case.
- The CLI keeps the OS trust store only (R-3.3.62); the headless-sync proposal adds the warning
  there.
