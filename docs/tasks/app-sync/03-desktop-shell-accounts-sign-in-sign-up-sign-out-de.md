---
title: 'Desktop shell: accounts, sign-in, sign-up, sign-out, devices, TLS and the self-signed warning (step 4)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri, crates/vault-cli/src, crates/vault-core/src/sync, Cargo.lock, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/01]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.28]             # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/tests/accounts.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-21T21:46:31.389Z'
base: 2554447526e5080b045bc3bb2f4f232c325367d1
built: '2026-12-21T22:29:22.297Z'
built-tree: 47f4af91930488ed5bcc5f0a597aab325fab1b7c
units: [app-shell, dependencies, vault-cli, vault-core-sync]
blocked-by:
---

## Brief

Build step 4: §3.1 "Accounts, sign-in and tokens", §3.11 "Security" (TLS rules; the self-signed
certificate warning with its SHA-256 fingerprint, pinned per server in the accounts file, warned
again on change, owner 2026-12-19), §4.1, §4.5, and the decision
2026-12-19-app-sync-sign-in-shared-with-the-cli-folders-linked-when-no-. The desktop shell (Rust,
app/src-tauri) keeps accounts in the OS keychain with the fallback file, shared with the CLI
(crates/vault-cli/src/remote.rs: move shared code into vault-core where both need it); Tauri
commands for sign-in, sign-up, sign-out, the device list and revoking. Test against a real
`allmend-server` (test-support), never a mock (E5): sign-in, sign-out, a revoked token signs out,
the self-signed warning and pin.

Read first: docs/proposals/app-sync.md (accepted; every §Q answered in "Q-a. Answers"), its
§5 "Tests and verification" and §3.14 "Spec changes in the build steps", CLAUDE.md, and the
decisions of 2026-12-19 and 2026-12-21 on app sync (`discipline decisions search app sync`).
Already built: step 8 (async `AsyncTransport`/`SyncClient::sync_async`, `block_on`; commit dab4780)
and step 3 (server: session cookie R-3.8.17, `POST /client-errors` R-3.8.18, `[web] dir`
R-3.8.19; commit b7c921b). Update the spec where behaviour changes, record conventions as decisions
or in "Built", and mark anything the proposal says "(verify)" that you could not verify as an
assumption (`discipline assumptions add`).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

- `app/src-tauri/tests/accounts.rs` (acceptance; Tauri's IPC layer, a real `allmend-server` on
  SeaweedFS, E5):
  - `r_3_4_32_sign_up_in_and_out_and_the_devices_against_a_real_server`: plain `http` to another
    host refused before anything is sent; a refused password names its field; sign-up; the token
    in the owner-only `credentials` file of the config folder and nowhere else (`accounts.json`
    holds no token); `signupClosed`; `invalidCredentials`; signing in again revokes the earlier
    token; the device list; revoking another device; a token revoked on the server signs this
    computer out (`signedOut`, the account gone from the list); sign-out revokes the token; revoking
    the own device signs out; a sign-out while the server is down forgets the token and says the
    server was not told; the server logged no error.
  - `r_3_4_33_a_self_signed_certificate_only_after_the_user_accepted_it`: a TLS proxy with the
    fixtures in `tests/fixtures/tls` in front of the server: the self-signed warning with the
    SHA-256 fingerprint and nothing kept; a wrong fingerprint refused; accepted (in any case) and
    pinned; a renewed certificate warns as changed with both fingerprints while the sign-in stays;
    accepted again; forgotten, it warns again; expired (a self-signed CA certificate, the case
    webpki's check order matters for), another name and an unknown issuer refused and never
    acceptable; a pinned certificate that has expired refused. Checked to fail with the date check
    taken out.
- `app/src-tauri/src/accounts/tls.rs`: `http` only to this device, with a property test that no
  `http` address to another host passes and every `https` one is canonical once; only
  self-signed and changed certificates acceptable; the problem's JSON.
- `app/src-tauri/src/accounts/mod.rs`: the server's refusals as UI codes and fields; the device
  name default; the error's JSON.
- `crates/vault-core/src/sync/account/tests.rs`: the owner-only file without a keychain; the
  keychain first, the file as fallback, and no stale file copy after a keychain sign-in; nowhere
  to keep a token; `accounts.json` keeps unknown fields and the certificate after sign-out and is
  never overwritten when unreadable; the config folder from the environment (moved from the CLI);
  a property test that server URLs are canonical once; `Credentials` keep the token out of debug
  output. The Windows access-list tests moved with their code to `account/owner_only.rs`.
- The CLI's `tests/sync_e2e.rs` login (file fallback, mode 0600, nothing in the vault) passes
  unchanged on the shared store.

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- Decisions `docs/decisions/2026-12-21-accounts-live-in-vault-core-s-sync-account-shared-by-the-cli.md`
  (`vault_core::sync::account`: `Credentials`, `AccountStore`, the `Keychain` trait, `accounts.json`,
  `AccountApi`, `sign_in`/`sign_up`/`sign_out`; the CLI's credentials code and its Windows
  access-list code moved there) and
  `docs/decisions/2026-12-21-the-desktop-app-checks-server-certificates-with-its-own-rust.md`
  (rustls with rustls-platform-verifier, webpki for the self-signed case, the pin).
- Spec: R-3.3.61 (the account listed in `accounts.json`; a keychain sign-in removes the file
  copy), new R-3.4.32 (accounts in the desktop app) and R-3.4.33 (how the app reaches a server).
  R-3.4.31 was taken (merge without a common version), so the new rules are 32 and 33.
- Tauri commands (`app/src-tauri/src/accounts/`): `accounts_list`, `accounts_sign_in`,
  `accounts_sign_up`, `accounts_sign_out`, `accounts_devices`, `accounts_revoke_device`,
  `accounts_check_certificate`, `accounts_accept_certificate`, `accounts_forget_certificate`;
  errors `{code, message, field?, certificate?}`, the certificate as `{kind, fingerprint…}`. The UI
  (step 6) is not part of this task.
- Dependencies of the app: keyring (the CLI's), rustls, rustls-platform-verifier, rustls-webpki
  (all in the lockfile through reqwest); dev: tokio, tokio-rustls. No new crate in Cargo.lock.
- Conventions: `ALLMEND_KEYRING=off` leaves the keychain out in the app as in the CLI; the
  blocking HTTP client and the keychain run on a thread of their own (each starts its own
  runtime); a `/healthz` request probes the certificate; device ids are checked before they reach
  a path.
- Assumptions (reported to the workflow; marked in the spec): signing in again replaces the
  sign-in and revokes the earlier token; sign-out while the server is down forgets the token
  anyway; with a pinned certificate an OS-trusted other certificate also warns as changed;
  revoking this computer's own device signs out; the CLI keeps the OS trust store only (a
  self-signed server pinned in the app is not reachable from `allmend sync` until the
  headless-sync proposal).
- Nothing the proposal marks "(verify)" concerns this step (Android Keystore and stronghold are
  phase 3 / turned down; the browser's service worker rule is step 9/18). The keychain itself is
  not exercised here (no keychain on this machine; CI's Windows and macOS builds are the place,
  §5); its adapter is the CLI's.
