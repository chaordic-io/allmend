---
title: App sync — the desktop and web apps sign in to a sync server and keep their vaults in sync
status: proposal             # proposal | accepted | building | built | dropped
date: 2026-11-29
area: [sync, ux]
decisions: []                # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Did we not have an app sync proposal? But if not, write it." (product owner, 2026-11-29)

There was none. Phase 2 (docs/proposals/sync-server.md) built `allmend-server`, the sync client in
`vault-core`, `allmend login/remote add/clone/sync/watch`, the web client and remote MCP. Its step 4
named "desktop sync status and conflict cards", but neither app syncs yet: "app sync" is the
roadmap item after the MVP (.agents/STATUS.md "Roadmap" 2; docs/SPEC.md section 7).

## Summary

- **What:** the desktop app (Tauri) and then the web app sign in to an `allmend-server` server, connect
  their vaults to server vaults, and keep them in sync in the background. They use the sync client
  that is already built (`vault-core::sync`, R-3.4.20 to R-3.4.30). No new merge and no new
  protocol. Mobile reuses the desktop work in phase 3.
- **Sign-in:** email and password (R-3.8.4) give a device token. On the desktop the token goes in
  the OS keychain, under the same entry the CLI uses, so the app and the CLI on one machine are one
  device. Without a keychain it goes in an owner-only file in the user's config folder, never inside
  a vault folder (CLAUDE.md hard rule; §Q1). On the web, the server sets an HttpOnly cookie and the
  web app syncs with the server that serves it (§Q2).
- **Connecting:** "Upload to server" makes a new server vault from a local one. "Open from server"
  downloads a server vault into a new folder. A non-empty folder can't be linked to a server vault
  that already has files: with no common base, the merge would double text (§Q3).
- **The loop:** the existing `SyncRunner` (server events, a 1 s debounce after edits, backoff from
  1 s to 60 s), one per connected vault. New: an extra round on window focus and after the computer
  wakes, a safety round every 5 minutes, and a lock so the app and the CLI or stdio MCP never run
  rounds on one folder at once.
- **In the UI:** a status per vault (on this device, synced, syncing, offline with N waiting,
  signed out, access lost, error) and the files that sync skips. Conflict cards (R-3.6.24) get the
  core API they are missing. "Take this" becomes a claim the server confirms (R-3.4.30). The Changes
  feed names people, devices and agents from the server.
- **Security and observability:** the app talks HTTPS only, except to the device itself. A
  certificate the OS doesn't trust is refused with a clear message (§Q4). Each sync request carries
  a `traceparent`. Internal client errors go to a new `POST /client-errors` endpoint on the server
  (CLAUDE.md E9; decision 2026-11-27-internal-client-errors-are-reported-through-a-platform-port).
- **Tests:** a real `allmend-server` with SeaweedFS (the existing `test-support` harness), desktop and web
  e2e journeys against it, and the journey the product owner asked for: an agent on the server
  completes a task, and the app shows it.
- **It unblocks:** notifications, review mode and agent triggers (agent-collaboration step 6),
  approvals, cross-device version history, and phase 3 (mobile).
- **Effort:** about 40 h of agent time over 11 steps. Desktop first (steps 1–7, about 25 h), then the
  web (steps 8–10, about 12 h).

## Assumptions

Each assumption stands for a question in §Q. None of them is decided yet: `discipline decisions
search` for sync, keychain, certificate and "app sync" found only the CLI's keychain decision and
the claim decisions, both cited below.

- The app and the CLI share one keychain entry per server (§Q1).
- On the web, the app syncs only with the server that serves it, signed in by cookie (§Q2).
- A non-empty local folder is never linked to a server vault that already has files (§Q3).
- Certificates are checked by the OS. Plain `http://` is allowed only to the device itself (§Q4).
- Revoking a device or signing out never deletes local files (§Q5, §Q6).
- Signed in, the app's person is the member's handle in that vault (§Q7).
- The device keeps one account per server (§Q9).
- Sharing (invites, members) stays in phase 4. This proposal shows members' names but doesn't
  manage members (§Q11).

## Purpose fit

- **Success measure:** "uses it daily as their only task manager and notebook by the end of phase 3"
  (SPEC 0) needs the product owner's devices in sync. Today that only works through the CLI.
- **"No edit is ever lost":** that measure now reaches the apps. Conflict cards make the callouts
  usable, a signed-out or offline vault keeps its edits, and nothing deletes local files.
- **Positioning:** "people and their agents work as equals … locally or against the server". With
  app sync, an agent on the server (remote MCP) and a person in the app see the same vault.
- **Non-goals:** none is touched. There is no E2EE (SPEC 0) and no permissions finer than a vault.

## 1. Current state

**Sync client (built, used by the CLI only)**

- `SyncClient` (crates/vault-core/src/sync/client.rs:243) runs one round at a time: `sync()` at
  :297, with an in-process round lock at :275. `SyncStatus` (:61) is Idle, Syncing, Synced{rev},
  Offline{pending} or Error{message}.
- `SyncRunner` (crates/vault-core/src/sync/runner.rs:56) runs native threads: it follows the event
  stream, pushes after a 1 s debounce and backs off from 1 s to 60 s (R-3.4.26).
- `SyncClient::confirmed` (crates/vault-core/src/sync/confirm.rs:39) is the server-confirmed claim
  (R-3.4.30).
- `HttpTransport` (crates/vault-core/src/sync/http.rs:21) uses blocking `reqwest` with rustls.
  `SyncTransport` is a synchronous trait (crates/vault-core/src/sync/transport.rs:91).
- The HTTP transport and the runner aren't built for `wasm32` (crates/vault-core/src/sync/mod.rs:11-14).
- Base and sync state live in `.allmend/local/sync/` (R-3.4.21). The member's role is cached there
  too (decision 2026-11-28-web-links-in-task-titles-open-through-a-shell-command-the-me).

**CLI (built)**

- crates/vault-cli/src/remote.rs:
  - `login` (:375): keychain service `allmend`, account the server URL (:90), with an owner-only
    file as fallback (:94-:147; decisions 2026-11-25-the-cli-keeps-device-tokens-in-the-os-keychain-through-the-k
    and 2026-11-27-the-cli-credentials-file-is-owner-only-on-windows-through-ic);
  - `clone`, which used to copy the user-file credentials into the vault's
    `.allmend/local/credentials`; since the publishing pass (2026-12-02, §Q12 (a), built) no login
    is ever written into a vault, and an old vault file is moved out on first use (R-3.3.61, R-3.3.63);
  - `watch` (:724) and `claim_confirm` (:681).
- `remote.json` per vault, never synced (R-3.3.62).

**Desktop shell (no sync)**

- `vault-core` is already built with the `http` feature (app/src-tauri/Cargo.toml:26).
- `core_sync_status` always answers `{state: "local"}` (app/src-tauri/src/core.rs:1223).
- `core_list_conflicts` returns nothing (core.rs:1215).
- Each mounted vault has a file watcher (core.rs:412).
- The webview makes no network requests: the CSP's `connect-src` is `'self' ipc:
  http://ipc.localhost` (app/src-tauri/tauri.conf.json). Sync from Rust keeps it that way.

**UI**

- One `SyncStatusIndicator` (app/src/shell/SyncStatusIndicator.tsx) for all vaults.
- `SyncStatus` and the `syncStatus` core event are defined (app/src/core/types.ts:886, :894;
  app/src/core/api.ts:164).
- Settings says connecting to a sync server comes later (R-3.6.25; app/src/shell/views/SettingsView.tsx:31).
- The conflict-card e2e journey waits for the core API: `needsCoreApi` at
  app/src/test/e2e/vault.e2e.ts:73.
- "Take this" is a local claim (R-3.6.70, R-3.4.30 last sentence).

**Web**

- `syncStatus` is `local` (app/src/core/wasm.ts:318). `crates/vault-wasm` has no sync bindings.
- `reportError` is a no-op (app/src/platform/web.ts:44).
- The CSP's `connect-src` is `'self' ipc: …` (app/vite.config.ts:24).

**Server**

- Routes are in crates/allmend-server/src/http/mod.rs:321-386:
  - `/auth/login`, `/auth/logout`, `/me`, `/me/devices` (list, revoke);
  - `/vaults` (list, create; the server picks the id, crates/allmend-server/src/http/vaults.rs:94);
  - the sync API and members.
- CORS covers only the OAuth routes (mod.rs:217-237).
- There is no client-error endpoint.
- The web build isn't served, although 05 lists "the web client as static assets".

**Conflicts**

- The merge reports each callout with the local text that stayed and the remote text it quotes
  (`ConflictInfo`, crates/vault-core/src/merge/mod.rs:112).
- That report isn't kept in history (R-3.4.24 keeps only the winner-rule fields and dropped
  duplicates).
- So, after the fact, nothing knows which local lines a callout stands against.

**Tests to build on**

- `test_support::Server::start(&Seaweed)` (crates/test-support/src/allmend-server.rs:93) runs the
  real server binary against SeaweedFS in a container.
- crates/vault-cli/tests/sync_e2e.rs.
- deploy/smoke.sh (compose).
- `make app-e2e-desktop` and `make app-e2e-web` (Makefile:105-111).

**Missing (this proposal)**

- Sign-in and token storage in the apps.
- Connecting vaults.
- Runners in the shell.
- Per-vault status.
- The conflicts API.
- Confirmed claims in the app.
- Actor names.
- Client-error reporting.
- A web transport and web sign-in.
- E2e suites against a server.

## 2. Requirements and sources

- **The OS keychain from Rust:** `keyring` 3.6 (already a workspace dependency, Cargo.toml:64)
  supports the macOS and iOS Keychain, the Windows Credential Manager and the Linux Secret Service.
  It has no Android store in 3.x. Source: docs.rs/keyring/3.6.3 **(verify)**. Mobile is phase 3.
- **Linux Secret Service:** needs a running provider (GNOME Keyring, KWallet). A Flatpak build
  needs `--talk-name=org.freedesktop.secrets` or the Secret portal. Sources: Flatpak docs
  "Sandbox permissions", freedesktop Secret Service API **(verify)**. Without a provider, the
  fallback file applies (R-3.3.61 pattern).
- **macOS Keychain:** an item's access list is tied to the app's code signature, so an unsigned or
  re-signed build may ask again after each update. Source: Apple "Keychain Services" and "Access
  Control Lists" **(verify)**. Builds are unsigned today (STATUS "Follow-ups").
- **Windows Credential Manager:** generic credentials are protected per user by DPAPI, and a blob
  is limited to about 2,560 bytes (`CRED_MAX_CREDENTIAL_BLOB_SIZE`). Source: Microsoft Learn
  `CREDENTIALW` **(verify)**. Our entry is under 200 bytes.
- **Tauri plugins:** `tauri-plugin-stronghold` keeps secrets in an encrypted file. Its docs mark
  it for removal in Tauri 3. Source: v2.tauri.app/plugin/stronghold **(verify)**. Not chosen
  (§4.1).
- **Window focus:** Tauri 2 emits `WindowEvent::Focused(bool)`. Source: docs.rs/tauri/2 `WindowEvent`
  **(verify)**. Tauri has no sleep/wake event **(verify)**, so a wake is detected as a jump in the
  wall clock between timer ticks *(convention)*.
- **TLS:** `reqwest` 0.13 with `rustls` checks certificates through `rustls-platform-verifier`
  (Cargo.lock: reqwest 0.13.5 depends on it). That uses Security.framework on macOS, the Windows
  certificate APIs, and the system roots on Linux. Sources: docs.rs/reqwest/0.13 and
  docs.rs/rustls-platform-verifier **(verify)**. So a private CA that the user installed in the OS is
  trusted, and a bare self-signed certificate is not.
- **Server-sent events in browsers:** `EventSource` can't send an `Authorization` header (it only
  has `withCredentials`), so a bearer token can't open `GET /events`. Source: WHATWG HTML
  "Server-sent events" **(verify)**. The ways around it are cookies, or a streamed `fetch` that
  reads `text/event-stream` by hand.
- **Cookies:** `HttpOnly; Secure; SameSite=Strict` keeps the cookie from scripts and from
  cross-site requests. Sources: RFC 6265 and the 6265bis draft, MDN "Set-Cookie" **(verify)**.
  Browsers block third-party cookies more and more, so a web app on one origin can't hold sessions
  for other servers. Source: MDN "Third-party cookies" **(verify)**.
- **Native sign-in with OIDC later:** the system browser with a loopback redirect or a claimed
  scheme, and PKCE. Source: RFC 8252 **(verify)**. Not in this proposal: only local passwords exist
  (SPEC 3.8).
- **Page Visibility API** for "focus" on the web (`visibilitychange`). Source: W3C/WHATWG
  **(verify)**.

## 3. Design

### 3.1 Accounts, sign-in and tokens

**Settings → Accounts** (new, above Vaults)

- **Server list:** each server shows its URL, the signed-in email, this device's name, and Sign
  out.
- **Signing in:**
  - "Sign in to a server" asks for the server URL, email and password, and a device name (the
    host name by default, as in R-3.3.61).
  - The shell calls `POST /auth/login` and gets a device token (R-3.8.4).
  - The password goes from the webview to Rust over IPC once and is never kept or logged
    (R-3.8.3).
- **Sign-up:** "Create account" shows when the server accepts sign-ups. The shell asks for that by
  trying the sign-up itself and treating a refusal as "closed" *(convention)*. A server still
  without accounts always accepts the first one (R-3.8.2).
- **Devices:** a list from `GET /me/devices`, with Revoke (`DELETE /me/devices/{id}`). This device
  is marked and offers Sign out instead (R-3.8.6).

**Where the token is kept**

| Platform | Store | Fallback |
|---|---|---|
| Desktop (Linux, macOS, Windows) | OS keychain via `keyring`: service `allmend`, account the server URL, secret `{token, device_id, device_name}`, the CLI's entry (R-3.3.61; §Q1) | owner-only file `$XDG_CONFIG_HOME/allmend/credentials` (the CLI's user file; on Windows through `icacls`), with a visible warning in Accounts. Never `.allmend/local/` inside a vault folder: agents work in that folder |
| Web | HttpOnly cookie set by the server that serves the app (§Q2) | none |
| iOS, Android (phase 3) | iOS Keychain (`keyring` apple-native); Android Keystore through a small plugin **(verify)** | — |

- No token is ever written to a vault file or to `remote.json` (CLAUDE.md hard rule).
- Tokens never appear in logs or `Debug` output (R-3.4.28, E7).
- **Token scope:** a device token reaches every vault of its account, as built (R-3.8.6).
  Narrowing it to some vaults is a server feature for later, not needed for one person's devices
  *(convention)*.

**Sign-out**

- Calls `POST /auth/logout`, which revokes the token, then deletes the keychain entry.
- Every vault of that server turns to **signed out**: it stops syncing, keeps its files and its
  pending edits, and pushes them after the next sign-in (§Q6).
- A revoked token (401 on any request) does the same, with "Signed out on the server. Sign in
  again".

### 3.2 Connecting vaults

There are three entry points, all in Settings → Vaults and in the vault menu:

1. **Upload to server** (local vault, no remote):
   - `POST /vaults {name}` creates the server vault, then the shell writes `remote.json`
     (R-3.3.62) and runs the first round.
   - Every file is a put with no base, as in crates/vault-core/src/sync/tests.rs:136
     `r_3_4_22_first_push_and_clone`. Batches of at most 1,000 ops, and any vault size in one
     round (R-3.4.25).
   - The status shows "Uploading N of M files" from the round's batches *(convention)*.
   - The local config's vault id stays, and `remote.json` carries the server's id *(convention)*.
2. **Open from server:** lists `GET /vaults` and asks for an empty folder (or one it creates). It
   then does what `allmend clone` does (R-3.3.63) without copying credentials into the vault, and
   mounts the vault. On the web, the target is a new OPFS folder or a picked empty folder
   (R-3.12.1).
3. **Link a folder to an existing server vault:** refused when both sides have files (§Q3). With
   no common base, every file both sides hold would be merged against an empty base. Lines they
   share would be kept once at the edges, and the rest of both texts kept twice (R-3.4.10). No
   text is lost, but the notes would be doubled.
   - The refusal says why and offers the first two entry points.
   - Linking is allowed when one side is empty (an empty local folder is entry 2; an empty server
     vault is entry 1).

**Disconnect** removes `remote.json` and the sync state, and keeps every file. The server vault is
untouched *(convention)*.

### 3.3 The sync loop in the app

- **One `SyncRunner` per connected vault**, started when the vault mounts and stopped when it
  closes or its server signs out. It uses the shell's device id and name (`SyncOptions`,
  client.rs).
- **When a round runs:**
  - as built (R-3.4.26): at start; on each `head`, `rev` and `resync` event; 1 s after a local
    edit (the watcher's events, core.rs:412, and the app's own writes); after a failure that
    retrying can fix, with backoff from 1 s to 60 s;
  - new: on window focus, when the computer wakes, and at least every 5 minutes as a safety net
    if a stream silently stalls *(convention)*;
  - new: an event stream that hears neither an event nor a keep-alive for twice the server's
    interval is reopened *(convention)*.
- **One client per folder across processes** (new, in `vault-core`):
  - Rounds and confirmed writes take a lock file in `.allmend/local/sync/` (the vault's
    existing lock pattern, R-3.3.7), so the app, `allmend watch`, `allmend sync` and a stdio
    MCP agent in the same folder never run rounds at once. Today the lock is per process
    (client.rs:275), which R-3.4.21's "one client syncs a vault at a time" assumed was enough.
  - A process that finds the lock taken waits for it (a confirmed claim) or skips the round,
    since the holder will push its edits anyway (a timer round) *(convention)*.
- **Status events:** the runner's round results are pushed to the UI as `syncStatus` core events
  per vault (types.ts:894 gains a `vault` field). The pending count, skipped files and too-large
  files come from `SyncReport` (R-3.4.22, R-3.3.64).
- **Battery and mobile:** later. On phones (phase 3), rounds run in the foreground and on rescans
  (STATUS "Mobile file access"). The background follows the notifications proposal's push. The
  desktop has no battery mode: the event stream is idle until something changes.
- **Window closed:** sync runs while the app runs. Running in the background (tray, start at
  login) is the notifications proposal's setting, offered and off by default (its §Q2, answered
  2026-11-28).

### 3.4 Status in the UI

- **States per vault:**
  - *On this device* (no server);
  - *Synced*;
  - *Syncing* (with progress on a first upload or download);
  - *Offline · N changes waiting* (a normal state, styled as one, R-3.6.9);
  - *Signed out*: sign in again; edits are kept;
  - *Access lost*: 403 or 404, a vault removed or no longer shared. Its files are kept, and
    Disconnect is offered;
  - *Error*: the only state styled as a problem, with the error worded per code (R-3.6.10).
- **Where it shows:** the sidebar shows the most urgent state across the mounted vaults, in the
  order error, access lost, signed out, offline, syncing, synced. A click opens a popover with each
  vault's state, last sync time and skipped files. Settings → Vaults shows the same per vault (§Q8).
- **Skipped files** (too large, or a name the server or another device can't use, R-3.4.22): listed
  with the CLI's advice ("make it smaller to sync it", "rename it to sync it").
- **Translations:** every new string goes into the twelve catalogues, written for each market
  (CLAUDE.md). Times and counts use `Intl`.

### 3.5 Conflicts (R-3.6.24 gets its core API)

- **Core API:**
  - `Session::conflicts(scope)` lists the callouts in the vault's notes, with the note, the line,
    the kind (text, task title, frontmatter) and both sides (who, when, text);
  - `Op::ResolveConflict {path, line, keep: mine|theirs|both}` resolves one, as one minimal write
    by the app's actor (R-3.3.9), undoable.
- **Finding "mine":** the merge already reports the local text a callout stands against
  (`ConflictInfo.local`). The merge's history record (R-3.4.24) also keeps it, per callout
  *(convention: history, no format change)*.
  - **Keep theirs** replaces that local text, found right before the callout, with the quoted
    lines.
  - **Keep mine** removes the callout.
  - **Keep both** turns the quote back into plain text below.
  - If the local text has changed since, or the record is gone (another device merged, or
    history was compacted), Keep theirs is disabled, with "Edit the note to choose". Keep mine and
    Keep both still work (§Q10).
  - Task-title callouts (R-3.4.8) and frontmatter callouts (R-3.4.11) always know their local
    side: the task line, or the key.
- **UI:** the sidebar count links to the conflicts page, and a note shows its cards above the text
  (R-3.6.22, R-3.6.24). The marked e2e journey (vault.e2e.ts:73) runs.
- **Binary files:** the conflict copy `name (conflict date).ext` (R-3.4.15) is listed on the same
  page with "Keep this version" and "Delete the copy".

### 3.6 Claims become server-confirmed in the app

- In a connected vault, the shell routes `claim_task` and `release_claim` ops through
  `SyncClient::confirmed` (confirm.rs:39), as the CLI does (R-3.4.30; decision
  2026-11-29-a-claim-is-one-compare-and-swap-re-checked-under-the-lock-an).
- **Outcomes:**
  - committed: the claim succeeds;
  - another device's claim committed first: refused with who holds the task (R-3.6.70);
  - offline, or signed out: refused with "Can't take this while offline". This is a new refusal
    kind the app words (decision 2026-11-28-core-refusals-the-app-words-itself-carry-a-refusal-kind-besi).
- **The app's person:** signed in, the app's person is the member's handle in that vault, from
  `GET /vaults/{id}/members` (R-3.8.9). "Take this" then assigns the handle, and "Me" means the
  handle (§Q7). Local vaults keep today's behaviour (R-3.6.68).
- SPEC R-3.4.30's last sentence and R-3.6.70 change in the build step.

### 3.7 The Changes feed across devices

- Pulled changes are already recorded locally as their wire actor (R-3.4.23, R-3.4.27), so a
  synced device's feed shows other devices', people's and agents' changes from its first sync on.
  Older history stays on the devices that made it (version-history.md §Q8, answered (a) on
  2026-11-27).
- **Names:**
  - `user:<id>` becomes the member's handle or email (`GET /vaults/{id}/members`);
  - `device:<id>` becomes the device's name (`GET /me/devices`; another person's device shows as
    that person);
  - `agent:<name>` stays the token's name.
  - The names are cached in the app's data folder, not in `.allmend/local/` inside the vault,
    so no member's email sits where agents read *(convention)*. The cache is rebuilt from the
    server.
- Undo of a remote change is the existing merge-based undo (R-3.4.16). It is pushed as this
  device's next change.
- The filters stay as built (R-3.6.23). "Devices" now includes the other devices.

### 3.8 Several vaults and several servers

- Each vault has its own remote (R-3.3.62) and runner. Credentials are kept per server URL. Vaults
  from different servers can be mounted together, and the "All vaults" lists span them (decision
  2026-11-27-all-vaults-lists-merge-by-the-first-vault-s-view-and-keep-ot).
- One account per server per device (§Q9).
- On the web, one server: the one serving the app (§Q2).

### 3.9 Removing a device

- Revoking a device (from Accounts, on another device) ends its token. Its event streams close
  within `events_recheck_secs` (R-3.9.7), and its next request gets 401.
- That device turns to *signed out*. Its files and pending edits stay on it (§Q5). Signing in
  again creates a new device, which syncs on from the vault's bases. Edits that waited are pushed
  as any offline edits would be (R-3.4.22).

### 3.10 Offline-first

- Nothing in the UI waits for the network (06 "Sync status"). Every write goes to the local folder
  first, and sync follows.
- The only operations that need the server are:
  - claims and releases in a connected vault (by decision, §3.6);
  - sign-in, sign-up, device and vault lists;
  - Upload and Open from server.
- They say so when offline, and nothing else is refused.
- A vault whose server is gone keeps working locally. Its status says offline.

### 3.11 Security

- **TLS:**
  - The app connects over `https://` only. Plain `http://` is allowed only to the device itself
    (`localhost`, `127.0.0.1`, `::1`), for a compose setup on the same machine (§Q4). This is
    stricter than the CLI, which accepts any `http(s)://` (R-3.3.62).
  - Certificates are checked by the OS trust store (§2). A certificate the OS doesn't trust is
    refused with what is wrong (expired, wrong name, unknown issuer) and how to fix it: install the
    organisation's CA in the OS, or use a publicly trusted certificate.
  - There is no "ignore certificate errors" setting.
- **Desktop CSP:** unchanged. All server traffic runs in Rust, so the webview never reaches the
  server.
- **Web CSP:** `connect-src 'self'`. The app's own server is its origin.
- **Cookies (web):**
  - `HttpOnly; Secure; SameSite=Strict`, holding a device token. The server stores only its
    hash, as for every token (R-3.8.5).
  - Every state-changing request also needs a custom header (`X-Allmend-Client: web`), as a
    second guard against cross-site requests *(convention)*.
- **Rate limits** stay as built (R-3.8.10).
- **Logging:** login failures are expected outcomes and logged at info, never error (E9).
- **Tenant isolation:** the new endpoints get cross-vault isolation tests, as CLAUDE.md requires
  (`/client-errors` is account-scoped; the cookie auth path must reach the same grants as bearer
  auth).

### 3.12 Observability

- **Client errors:**
  - `POST /client-errors {code, operation, detail, app_version, platform}` with the device token
    (or cookie).
  - Rate-limited per token: burst 20, then 10 a minute *(convention)*.
  - `detail` is cut to 2,000 characters (as the desktop log does).
  - Logged once at error level with the trace id, and counted in `allmend_server.client_errors` by
    `platform` and `code`, never by user or path (R-3.8.14).
  - The app's `reportError` port (decision 2026-11-27-internal-client-errors-…) sends there when
    the vault's server is known and signed in, and to the local log otherwise. Only `internal`
    errors are reported, as decided.
- **Request tracing:** each sync request from the app sends a `traceparent` with a new trace id
  per round, so the server's spans and logs for one round share it. The shell logs the trace id
  with any failed round *(convention)*.
- The app exports no traces or metrics itself: it isn't a server process, as R-3.3.67 says for the
  CLI.
- **Quiet logs:** offline, 401, 403, conflicts and skipped files are expected states, so they show
  in the UI and are logged at most at info.

### 3.13 The web build

- **Transport:** the browser can only fetch asynchronously, and `SyncTransport` is synchronous.
  The trait becomes async (boxed futures), with one `SyncClient` for every platform. Native code
  drives it with a small `block_on` over the blocking transport, so the CLI and the runner keep
  their threads *(convention; alternatives §4.3)*. The web transport calls `fetch` through
  `wasm-bindgen`. Events come through a streamed `fetch` of `GET /events`, with the cookie sent.
- **Where it runs:** on the in-memory mirror (R-3.12.1), so the client's writes are journaled and
  flushed like any write (R-3.12.2). A round holds no lock across an `await`. Rounds across tabs
  are serialised by a Web Lock per vault (R-3.12.2's mechanism).
- **Serving:** `allmend-server` serves the web build as static assets at `/` (05 lists this; not built
  yet). The cookie session then works on the same origin.
- **Sign-in:** `POST /auth/login` with `{"session": "cookie"}` sets the cookie instead of returning
  the token. Logout clears it.

### 3.13a Agents: connect by URL, and the tokens list in Settings → Agents

From docs/proposals/agents-in-the-app.md (accepted 2026-11-29; decision
2026-11-29-agents-in-the-app-ship-in-the-first-release-local-agents-fir), which builds Settings →
Agents and the Agents page locally, before app sync:

- **Connect by URL:** once a vault syncs, the Agents page's "Connect an agent" also offers cloud
  agents (Claude.ai and ChatGPT connectors, other hosted agents): the server's `/mcp` URL and the
  OAuth flow it already has (`/.well-known/oauth-authorization-server`, SPEC 3.11), with the
  consent naming the agent, so its writes are attributed as `agent:<name>` like a local one's.
  Those agents can't reach a local folder, so they wait for this proposal.
- **§Q11's agent-token list joins Settings → Agents:** the server's tokens become a "Server
  tokens" part of the section agents-in-the-app creates (list and revoke, §Q11 (a)), beside the
  local connections, rather than a section of their own. Step 6's estimate is unchanged.

### 3.15 Live co-editing, only when two people have the same note open

Added 2026-12-01 at the owner's request ("Is there a way of making live co-editing conditional? As
in have a sync server broadcast what documents someone else has open in the vault, and force the
CRDT mode when that is the case?"). It builds the "Later: live co-editing" overlay of
docs/spec/04-sync.md, conditionally, without changing what the source of truth is
(docs/decisions/2026-11-25-markdown-files-are-the-source-of-truth-sync-merges-text-inst.md).

- **Presence.** An app with a note open tells the server so, with a heartbeat (every 15 s,
  *(convention)*); the server keeps "open by" per note in memory only, per vault, and sends
  presence changes on the vault's existing event stream (§3.3). Only members of the vault see it
  (R-2.6, the same check as the stream's re-check, R-3.9.7). Nothing about presence is stored in
  the vault or in history.
- **Switching on.** When a second participant opens a note someone has open, the server tells
  both; each app turns that note's editor into a live session: a Yjs document seeded from the
  same saved revision of the file (the base both agree on), edits relayed by the server per vault
  and note, others' cursors shown with their names. Agents never join a session: they keep
  writing files.
- **The file stays the truth.** One participant (the one who opened the note first; the next one
  if they leave, *(convention)*) writes the session's text through the normal sync path every few
  seconds and when the session ends, with compare-and-swap as any push does (docs/spec/04-sync.md). History, search,
  the index and agents see ordinary changes.
- **Outside edits during a session.** A change that reaches the note through sync while a session
  runs (an agent, another editor, a device not in the session) is diffed against the session's
  last written text and applied into the Yjs document as edits, so it shows live and is never
  overwritten. This is the bridge that keeps a CRDT from being the truth; it is the step the
  tests must pin hardest (property: any outside change during a session is in the file after the
  session's next write).
- **Switching off.** When one participant is left, or anyone loses the connection, the session
  ends; that participant's last write is a normal change, and the note is back to 3-way merging
  (offline, nobody is ever in a session). A session never blocks editing: if the relay fails, the
  editor keeps the text and the normal sync takes over.
- **What it needs:** Yjs and y-codemirror.next in the app (MIT *(verify)*), a relay and presence
  in `allmend-server` (in memory, per replica, relayed between replicas through Postgres
  `LISTEN/NOTIFY` as revisions are), isolation tests across vaults, and the outside-edit bridge.
  About 2–3 days on top of this proposal *(estimate)*. See §Q14–Q16.

### 3.16 Self-hosted and SaaS: one server, provisioned from either side

Added 2026-12-01 at the owner's request ("we need to support both self-hosting, as well as SaaS
hosting. It probably means that provisioning of the app sync needs to be possible from both a SaaS
service, or something self hosted. Not sure how to resolve that."). Already decided: the server is
self-hosted or run by us as SaaS (docs/decisions/2026-11-25-self-hosting-and-saas-with-local-disk-or-s3-compatible-stora.md),
and SaaS is "the same binary with Postgres and S3, plus multi-tenant config: quotas, billing hooks
and signup" (docs/spec/05-server.md, Deployment). What is open is how the apps and provisioning
handle both. Recommended shape: **one open server and one app; the difference is configuration
and where the app connects, never a second code path** (CLAUDE.md: customer-specific behaviour is
configuration on a generic engine, E4).

- **Standing up a server.**
  - Self-hosted: the operator runs the published image or compose file (docs/spec/05-server.md;
    `make image`, `make smoke` already prove it). The first account becomes the operator (R-3.8.2)
    and sign-up stays closed unless opened; members join by invite.
  - SaaS: we run the same image with `[signup] mode = "open"`, Postgres and S3, and a
    `[hosted]` section that turns on quotas and billing hooks. The billing itself (subscriptions,
    a payment provider) lives in a small separate service that calls the server's admin API, so the
    open server carries no payment code and self-hosters carry no SaaS code *(recommended, §Q18)*.
- **Connecting the app.** The sign-in screen (§3.1) offers two doors: "Allmend Cloud" (our SaaS
  URL, built into the app's configuration, not hard-coded logic) and "Your own server" (a URL).
  Both lead to the same sign-in, sign-up and vault lists; nothing else in the app differs.
- **Finding the server without typing a URL.** An invite link carries its server's URL, so joining
  a shared vault on a self-hosted server is one click. A company can also publish
  `https://<their domain>/.well-known/allmend` naming its server, so "Your own server" accepts an
  email address or a domain *(recommended, §Q19)*.
- **What differs by host, as configuration:** sign-up open or by invite; OIDC providers (SaaS:
  Google, GitHub, Apple; self-hosted: password, optionally the company's OIDC, docs/spec/05);
  quotas and plan limits (SaaS only); billing hooks (SaaS only). The app reads what a server
  offers from one endpoint (`GET /info`: name, sign-up mode, sign-in methods, limits) rather than
  from which door was used.
- **Moving between them.** A vault moves from SaaS to a self-hosted server and back with the
  existing export (`allmend-server export`, docs/spec/05 Backups) and Upload (§3.2), history
  included *(to verify in the build: the history archive's import)*; no lock-in is the claim the
  business model rests on (docs/proposals/business-model.md).
- **Administration.** A self-hosted operator manages accounts and invites from the app (a small
  "Server" page for the operator role) or the CLI; on SaaS the same page shows only the account's
  own vaults and plan *(recommended, §Q20)*.
- **Licence and the paid part** are business-model questions still open there (its §Q2, §Q5):
  this design works with any of their answers, as long as the billing service is separate.

### 3.17 Local agents on a synced vault: who made the change

Added 2026-12-01 (owner: "does local agents work well with the intended sync server?"). A local
agent (`allmend mcp` over stdio, or the CLI with `--as agent:<name>`) writes the vault folder on a
device; the app's sync pushes those writes like any other. That works, offline included, and
claims stay server-confirmed (R-3.4.30). The gap: a push made with a device token is recorded as
its user and device (R-3.9.8), and local-only actors map to the pushing device (R-3.4.27), so an
agent's change reaches the server and every other device as the person's. The Changes feed, the
Agents page, scorecards, "agents undo only their own changes" (R-3.10.42) and bulk undo by agent
then see it as the person's.

- **The device vouches for its agents** *(§Q22 (a))*: a pushed change carries its actor; the
  server accepts `agent:<name>` from a device token and records it as that agent, with the device
  and the device's user as who vouched ("agent:claude, on Wille's laptop"). Not a privilege
  escalation: the device can already write anything as its user; the label only says more. The
  agent's name must be a valid agent name (R-3.3.88); `user:` and `device:` actors other than the
  device's own are refused. Every device then shows, undoes and counts the agent's work as the
  agent's.
- **Optionally, an agent token per local agent** *(§Q22 (b))*: Connect can issue the agent its
  own server token (R-3.8.7), which the local `allmend mcp` uses for that agent's pushes, so the
  server knows the agent and enforces its role (a read-only agent can't push) and the owner can
  revoke it. Offered in Connect for agents that should be held to a role on the server; (a)
  stays the default.
- **Limits that stay:** without (b), the server can't hold a local agent to read-only (the local
  MCP enforces the role on that device only); a claim needs a connection (on purpose).
- **Cost:** (a) a field in the push and the server's change record, validation, isolation and
  attribution tests (~3 h); (b) Connect issues and stores a token per agent, the MCP's sync uses
  it (~4 h).

### 3.18 The server scales by adding replicas: no state of its own

Product owner, 2026-12-01: "one more thing re sync server, we should obviously be able to scale by
adding more servers, so should be stateless in itself". A requirement, not a question: any
request may reach any replica, and a replica can be added or removed at any time without losing
anything or needing sticky routing.

- **Already so** (docs/spec/05-server.md): vault data lives in the store, written with
  create-only conditional writes, so racing replicas are safe and the loser retries; accounts,
  members, tokens and invites live in Postgres; each replica's head cache is rebuilt from the store
  when missing and never trusted for a refusal; event streams fan out between replicas through
  Postgres `LISTEN/NOTIFY`; GC runs under a lease in the store. SQLite stays the single-server
  self-hosting option.
- **To fix in this round:**
  - **Rate limits** are token buckets per process (R-3.8.10), so N replicas allow N times the
    limit: count them in Postgres (a bucket row per key, updated atomically), keeping the
    per-process buckets for SQLite.
  - **Remote MCP sessions** (R-3.13.2) keep caches on the replica's disk: they become caches any
    replica rebuilds, and the MCP session id and its state live in Postgres, so `/mcp` needs no
    sticky routing.
  - **The web sign-in session** (§3.1) lives in Postgres, never in a replica's memory.
  - **Presence and the co-editing relay** (§3.15) fan out through `LISTEN/NOTIFY`, as revisions do.
- **Proved by a test:** a smoke run with two replicas behind a round-robin proxy, Postgres and the
  store, running the app-sync journeys and the remote MCP journey; a replica is stopped and started
  mid-run, and nothing is lost or refused that one server would have accepted. Isolation tests
  run against both replicas.

### 3.14 Spec changes in the build steps

- SPEC 3.4.1:
  - the cross-process lock (R-3.4.21);
  - the extra round triggers (R-3.4.26);
  - the async transport (R-3.4.28).
- R-3.4.30's last sentence.
- SPEC 3.6:
  - R-3.6.9, the states per vault;
  - R-3.6.24 and R-3.6.25;
  - new rules for Accounts and Connect;
  - R-3.6.70.
- SPEC 3.8: the cookie session and `/client-errors`. SPEC 3.12: the web sync.
- docs/spec/06-ux.md "Settings" and "Sync status". docs/spec/05-server.md: the static assets.
- One decision per answered question, plus the technical conventions above that someone could
  revisit: async transport, lock file, and the conflict side kept in history.

## 4. Options considered

### 4.1 Where the desktop keeps the token

- **The OS keychain through `keyring`, shared with the CLI** *(recommended, §Q1)*:
  - No new dependency.
  - The decision for the CLI already weighed and rejected the kernel keyring and libdbus
    (2026-11-25-the-cli-keeps-device-tokens-in-the-os-keychain-through-the-k).
  - One device per machine, and `allmend sync` in a vault the app opened just works.
- **A separate keychain entry for the app:** the app and the CLI count as two devices. Signing
  out of one leaves the other signed in. That is clearer in the Devices list, but it means two
  sign-ins.
- **`tauri-plugin-stronghold`:** an encrypted file with its own password or key. It is set to be
  removed in Tauri 3 **(verify)**, and it adds a password to remember or a key to store somewhere,
  which only moves the problem.
- **A file only:** weaker than the keychain wherever one exists (E7). It stays the fallback.

### 4.2 Web sign-in

- **An HttpOnly cookie on the serving server's origin** *(recommended, §Q2)*:
  - Scripts can't read it, so an XSS bug can't take the token away.
  - `EventSource` and streamed `fetch` send it.
  - The cost: the web app syncs with one server, the one that serves it.
- **A bearer token in IndexedDB:** any server, from a web app hosted anywhere (with CORS on the
  sync API). Any script on the origin can read the token, and `EventSource` can't send it
  (§2), so events need hand-read `fetch` streams.
- **OAuth 2.1 with PKCE from the web app** (the server already has it for MCP, SPEC 3.11): its
  tokens are agent tokens by decision (2026-11-25-remote-mcp-auth-oauth-2-1-grants-issue-agent-tokens-idempote),
  so this would mean a new grant type for device tokens. It's worth doing when the SaaS adds OIDC.

### 4.3 The web transport

- **An async `SyncTransport`, one client, `block_on` natively** *(convention)*:
  - One implementation of the round (E2).
  - Native code keeps blocking `reqwest` and plain threads.
  - About 3 h to convert client.rs, confirm.rs and their tests.
- **A sans-IO client** (the core returns "fetch these", and the shell performs them): the cleanest
  for every platform, but it is a rewrite of the 1,332-line client. Kept in mind for mobile, if
  `block_on` falls short there.
- **The sync client in a Web Worker with synchronous XHR:** no change to the trait. But the session
  and mirror live on the main thread, and synchronous XHR is a legacy path **(verify)**. Turned
  down.
- **An async copy of the client for WASM only:** two implementations of the protocol. Turned down
  (E2).

### 4.4 A vault on both sides

- **Refuse, and offer Upload or Open** *(recommended, §Q3)*: nothing is doubled, and nothing is
  lost.
- **Link and merge every file against an empty base:** no text is lost, but shared content is kept
  twice in each differing note (R-3.4.10).
- **Link with the server winning** (local files that differ become conflict copies): no text is
  lost, but a vault full of `(conflict …)` notes is hard to clean up.
- **Link with a two-way merge that treats the common lines as the base:** that is a new merge mode
  to build and prove (property tests, R-3.4.14) for a one-off situation. Not now.

### 4.5 Certificates on self-hosted servers

- **The OS trust store only, no override** *(recommended, §Q4)*: the same rules as the browser and
  the CLI, and a private CA works once it is installed.
- **Trust-on-first-use pinning** of a self-signed certificate's fingerprint, after the user
  confirms it: convenient for a home server. It is a second trust model to explain, and a
  certificate renewal looks exactly like an attack.
- **An "ignore certificate errors" switch:** turned down (E7, secure by default).

### 4.6 Conflict "Keep theirs"

- **Record each callout's local text in the merge's history record** *(convention)*: no format
  change. "Keep theirs" is available while that text is still in place.
- **Mark the local stretch in the file** (for example a closing `> [!conflict-end]` line or a line
  count in the header): always resolvable, but it changes the format (R-3.4.13, docs/spec/01) and
  every reader of the callouts, and adds noise for people and agents reading the file.
- **Only Keep mine and Keep both:** simplest, and weaker than R-3.6.24 promises.

## 5. Tests and verification

- **Core (unit and property):**
  - The cross-process sync lock: two processes, one round at a time. This means a test that starts
    the CLI's binary next to an in-process client.
  - `Session::conflicts` and `Op::ResolveConflict` for each kind. A property: resolving any
    callout the merge produced, with any choice, leaves a note with no `[!conflict]` from it, and
    loses neither side's text for "both" (R-3.4.14 style).
  - Keep theirs is refused when the local text moved on.
  - The async transport conversion keeps every existing test in crates/vault-core/src/sync/tests.rs
    green, unchanged (CLAUDE.md "fix the code, not the tests").
- **Server, against the real database and store** (`crates/allmend-server/tests/db`, SQLite and
  Postgres):
  - `POST /client-errors`: one error log line with the trace id, which the test asserts, as
    CLAUDE.md requires for a failure path; the rate limit; no personal data in labels.
  - The cookie session: login, every sync route, logout; a missing CSRF header refused; a
    cross-vault isolation test for cookie auth.
  - Static assets served.
- **Desktop shell (`app/src-tauri/tests`, mock runtime plus a real `Server` with SeaweedFS
  through `test-support`):**
  - sign-in, sign-out, revoked token → signed out;
  - upload, open from server, refused link;
  - runner status events;
  - confirmed claim; offline claim refused;
  - certificate refusal against a local TLS server with an untrusted certificate;
  - `http://` refused except to loopback;
  - the keychain fallback file in the user config folder and never in the vault (asserted on
    disk).
- **UI (vitest):** the status per vault and the most urgent state; the skipped-files list; Accounts
  and Devices; conflict cards; actor names in Changes; every new string in all twelve catalogues
  (i18n completeness in the gate).
- **E2e** (Playwright for the web build, tauri-driver for the desktop app; an `allmend-server` and
  SeaweedFS started by the suite):
  1. Two devices: a task completed on device A shows on device B within 5 s, and Changes on B names
     A's person.
  2. Offline: B goes offline, both edit one note, B comes back, the conflict card shows, and Keep
     both resolves it on both.
  3. **Agent on the server** (product owner, 2026-11-28; STATUS "Follow-ups"): an agent token, a
     remote MCP session that completes a task, and the app showing the task done with the agent's
     name in Changes.
  4. **A decision answered in the app, read by the agent:** a person completes a decision task with
     an Outcome in the app, and the agent's `get_task` through `/mcp` returns the outcome.
  5. Claims: the app's "Take this" while a remote MCP session holds the task is refused with the
     holder's name.
  6. Sign-out keeps the files; signing in again pushes the waiting edits.
- **Smoke** (`deploy/smoke.sh`): add the web build served at `/`, a cookie login and one sync
  round; and the agent-on-server step through `/mcp`.
- **The slow suites run in the main session after the agents** (CLAUDE.md "Commands"). Windows and
  macOS keychain behaviour is checked in CI builds: the `cli-windows` pattern extended to the app
  shell's keychain tests.
- The review loop covers the new and changed units at the end (CLAUDE.md "Review loop").

## 6. Build steps

Each step's estimate includes about 1 h of verification: lint, the affected tests, and the e2e
suites where named.

| # | Step | Estimate |
|---|---|---|
| 1 | Core: the cross-process sync lock; runner triggers (focus/wake/5-minute round, stalled-stream reopen); status per vault, with signed out and access lost; spec 3.4.1 | 3 h |
| 2 | Core: `Session::conflicts`, `Op::ResolveConflict`, the callout's local text in the merge record; property tests; spec R-3.6.24 and R-3.4.24 | 3.5 h |
| 3 | Server: `POST /client-errors` (log, metric, limit); the cookie session with its CSRF header; static web assets at `/`; isolation tests; spec 3.8 and 05 | 3.5 h |
| 4 | Desktop shell: accounts (keychain, fallback file), sign-in, sign-up, sign-out, devices, TLS rules; Tauri commands and tests against a real server | 3.5 h |
| 5 | Desktop shell: Upload, Open from server, refused link, Disconnect; a runner per vault; status events; `traceparent`; client-error reporting | 3.5 h |
| 6 | Desktop UI: Settings → Accounts and Vaults, the status indicator and popover, skipped files, conflict cards page and note cards; twelve catalogues; vitest; spec 3.6 and 06 | 3.5 h |
| 7 | Claims through `confirmed` in the app, handle as the app's person; actor names in Changes; desktop e2e journeys 1–6; R-3.4.30, R-3.6.70 | 3.5 h |
| 8 | Core: async `SyncTransport` with native `block_on`; all sync tests unchanged and green | 4 h |
| 9 | Web: the fetch transport and event stream in `vault-wasm`; sign-in by cookie; Upload, Open, status, conflicts, claims; Web Lock per vault; spec 3.12 | 4 h |
| 10 | Web e2e (Chromium and WebKit) journeys 1–6; smoke additions (served web, cookie round, agent on server) | 3.5 h |
| 11 | Decisions for the answers and conventions, STATUS and the dependent proposals' notes, the review loop over the changed units, the full gate | 3 h |
| 12 | Hosting (§3.16): `GET /info`; the two doors on sign-in; invite links with the server URL; `/.well-known/allmend` discovery; `[hosted]` config with quotas and a billing webhook (no payment code); isolation and config tests; spec 05 and 3.8 | 4 h |
| 13 | Hosting: the operator's "Server" page; vault move SaaS ↔ self-hosted with history (export, Upload), in the smoke run | 4 h |
| 16 | Stateless replicas (§3.18): rate limits in Postgres, MCP sessions rebuildable with their id in Postgres, the web session in Postgres; the two-replica smoke run with a replica restarted mid-run; spec 05 and 3.8 | 6 h |
| 15 | Local agents' attribution (§3.17, §Q22): the actor in a push, its validation and recording; per-agent tokens from Connect for the local MCP; attribution and isolation tests on a real server | 7 h |
| 14 | Live co-editing (§3.15), if §Q14 (b): presence on the event stream; the relay; Yjs sessions in the editor; the outside-edit bridge with its property tests; attribution; twelve catalogues; e2e with two browsers | 2–3 days |

Total: about 39 h, plus about 8 h for hosting (steps 12–13, §3.16) and 2–3 days for live co-editing if it is in this round (§Q14), plus about 2 h with §Q11 (a): Settings → Agents lists and revokes agent tokens,
added to step 6. Steps 1–3 can run in parallel. Steps 4–7 depend on 1, 2 (for step 6) and 3 (for
client errors). Steps 8–10 come after 7, but step 8 can run in parallel with 4–7.

### What app sync unblocks

- **Notifications** (proposals/notifications.md, "after app sync"): the account as "you", the
  server's events, and push per device.
- **Review mode and triggers** (proposals/agent-collaboration.md step 6): an agent's changes
  reaching the app across devices; `next --wait` on the server's event stream; the "Unreviewed"
  badge with other devices' agents.
- **Approvals** (proposals/approvals.md, last in the queue): a person approving in the app, enforced
  by the server.
- **Version history across devices:** the feed covers other devices from the first sync
  (version-history §Q8 (a)).
- **Phase 3 (mobile):** the shell code, sign-in and status carry over. The mobile keychain and the
  TLS cross-compile follow-up (STATUS) come with it.
- **Insights** don't wait for app sync (insights.md: "before app sync").

## Q. Questions for the user

1. **Desktop sign-in shared with the CLI?**
   - (a) *(recommended)* One keychain entry per server for the app and the CLI. One sign-in, one
     device per machine. Without a keychain, an owner-only file in your user config folder, with a
     warning in Settings. Never in a vault folder.
   - (b) The app keeps its own entry, so the app and the CLI are two devices.
   - (c) A file only.
2. **Web sign-in:**
   - (a) *(recommended)* A cookie the browser keeps from scripts. The web app syncs with the
     server that serves it, so self-hosters get the web app from their own server.
   - (b) A token in browser storage. Any server from any web app, but a script bug could leak the
     token.
3. **A folder that has files, and a server vault that has files:**
   - (a) *(recommended)* Not linked. You choose "Upload as a new server vault" or "Open the server
     vault in a new folder", and nothing is doubled.
   - (b) Linked, and files on both sides are merged with no common history. Nothing is lost, but
     shared text appears twice.
   - (c) Linked, the server's version wins, and different local files are kept as conflict copies.
4. **Self-hosted servers and certificates:**
   - (a) *(recommended)* Only certificates your OS trusts, including your own CA once it's installed
     in the OS. Plain `http` only to this computer.
   - (b) Also offer to trust a self-signed certificate after showing its fingerprint.
   - (c) Also allow plain `http` to any address, with a warning.
5. **Removing a device:**
   - (a) *(recommended)* Revoking it stops its sync, and its files stay on it.
   - (b) Also delete the synced vaults on that device the next time it connects (a remote wipe).
6. **Sign-out:**
   - (a) *(recommended)* Vaults stay on disk as "signed out". Waiting edits are kept and pushed after
     you sign in again.
   - (b) Also offer to remove the downloaded vaults from this device.
7. **Signed in, who is "me" in a vault?**
   - (a) *(recommended)* Your handle in that vault. "Take this" assigns you, and "Me" filters by it.
   - (b) Keep today's local behaviour ("Take this" assigns nobody).
8. **Where sync status shows:**
   - (a) *(recommended)* One indicator in the sidebar with the most urgent state across vaults, and
     a click for each vault's state. Also in Settings → Vaults.
   - (b) An indicator beside each vault in the sidebar.
9. **Several accounts on one server from one device:**
   - (a) *(recommended)* One account per server per device for now.
   - (b) Several, each chosen per vault.
10. **Conflict "Keep theirs" after the note changed:**
    - (a) *(recommended)* Disabled with "Edit the note to choose" once the local text has changed.
      Keep mine and Keep both always work, and the file format stays as it is.
    - (b) Change the callout format to mark the local text, so Keep theirs always works.
11. **Scope:**
    - (a) *(recommended)* Accounts, devices and vaults only. Inviting people and managing members
      stays in phase 4 (sharing). Agent tokens: list and revoke in Settings → Agents (about 2 h more),
      and create them with `allmend token create` or remote MCP's OAuth consent.
    - (b) Also create agent tokens in the app (about 1 h more).
    - (c) No agent tokens in the app.
12. **The CLI's extra credentials copy:** `allmend clone` copies the token into the vault's
    `.allmend/local/credentials` (R-3.3.63), where an agent working in the folder can read it.
    - (a) *(recommended)* Stop writing it there, and keep only the keychain or the user config file.
      **Built** in the publishing pass (2026-12-02; decision 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va).
    - (b) Keep it.
13. **Order:**
    - (a) *(recommended)* Desktop first (steps 1–7), then the web (8–10), and mobile in phase 3.
    - (b) Desktop and web together.
    - (c) Desktop only for now.

14. **Live co-editing: when.** (§3.15)
    - (a) *(recommended)* Right after this proposal's steps, as its own step: ship sync with merge
      and conflict cards first (they lose nothing), then add sessions once presence and the event
      stream have run for real.
    - (b) In this round, as steps 12–14.
    - (c) Later, after notifications.
15. **Live co-editing: presence and privacy.** (§3.15)
    - (a) *(recommended)* Members of a vault see who has a note open (names on the note and in the
      tree); a person can turn off sharing their presence, and then never joins a session (their
      edits merge as today).
    - (b) Presence always on for members.
    - (c) Presence only inside a session, never "who has what open" in the tree.
16. **Live co-editing: attribution and undo.** (§3.15)
    - (a) *(recommended)* A session's writes record every participant as authors of that change
      ("ana and sam"), each person's Ctrl+Z undoes only their own typing (Yjs's per-user undo), and
      the Changes feed can undo the session's change as a whole.
    - (b) The writer is recorded alone.
    - (c) Each participant's edits written as separate changes (more history, exact authorship).
17. **Hosting: how the app offers servers.** (§3.16)
    - (a) *(recommended)* Two doors on sign-in: "Allmend Cloud" (our URL, from configuration) and
      "Your own server".
    - (b) A URL field only (the cloud URL typed like any other).
    - (c) Cloud only in store builds, own server only in direct downloads.
18. **Hosting: where the SaaS-only parts live.** (§3.16)
    - (a) *(recommended)* The open server has the generic hooks (quotas, a billing webhook, an
      admin API) behind configuration; payments live in a small separate service of ours.
    - (b) Everything, payments included, in the open server behind configuration.
    - (c) A closed SaaS fork of the server.
19. **Hosting: finding a self-hosted server.** (§3.16)
    - (a) *(recommended)* Invite links carry the server's URL, and `/.well-known/allmend` on a
      company's domain lets people sign in with just their email.
    - (b) Invite links only.
    - (c) A typed URL only.
20. **Hosting: administering a self-hosted server.** (§3.16)
    - (a) *(recommended)* A "Server" page in the app for the operator (accounts, invites, sign-up
      mode, storage use), plus the CLI.
    - (b) The CLI and config file only.
21. **Hosting: moving a vault between SaaS and self-hosted.** (§3.16)
    - (a) *(recommended)* Supported both ways with history, from the app (export, then Upload),
      tested in the smoke run.
    - (b) Export of the files only; history stays behind.

22. **Local agents' changes on the server.** (§3.17)
    - (a) *(recommended)* The device vouches for its agents: pushes carry the actor, and the
      server records `agent:<name>` with the device and user who vouched; plus (b) offered in
      Connect for agents that should be held to a role on the server.
    - (b) Only per-agent tokens: every local agent gets its own server token.
    - (c) Leave it: an agent's synced changes count as its device's person.

## Q-a. Answers


§Q14–§Q21 (live co-editing and hosting, added 2026-12-01): "I agree to all" (product owner,
2026-12-01): each takes its recommended answer, (a). §Q1–§Q13 are still open.

§Q22 (local agents' changes on the server, added 2026-12-01): "take your recommendations" (product
owner, 2026-12-01): (a), the device vouches for its agents, with (b) per-agent tokens offered in
Connect.
## Built
