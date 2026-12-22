# Assumptions: App sync — the desktop and web apps sign in to a sync server and keep their vaults in sync

Proposal: [docs/proposals/app-sync.md](../proposals/app-sync.md) · its tasks: `discipline tasks list --proposal app-sync`

<!-- Questions the spec didn't settle while the proposal was built. Each was built on the recommended option
(ticked), unless it is marked blocking. To answer, tick the question: with the ticked option unchanged it
confirms what was built; tick another option instead (and untick the built one), or "Other:" with a few
words, to have it changed. Agents process answered questions into decisions and move them to Settled.
Reference: /discipline:working, "Deciding, assuming, asking". -->

## Open

- [ ] **A1. Does the 5-minute interval round also run after a failure a retry cannot mend (signed out 401, access lost 403/404, protocol error)?** — built (task app-sync/01 · crates/vault-core/src/sync/runner.rs (run, on_interval); docs/SPEC.md R-3.4.26)
  The proposal adds the interval round as a safety net for a stalled stream; R-3.4.26 (decision 2026-11-27) says such failures are not retried until the next edit or event. Recorded as a convention in the decision; no user-visible wording involved.
  - [x] No: the interval round stands down until the next edit, server event or sync_now (focus/wake), as R-3.4.26 already says for such failures _(recommended, built)_
  - [ ] Yes: retry every 5 minutes whatever the last failure
  - [ ] Other:

- [ ] **A2. What does the runner report for a round skipped because another client of the folder holds the sync lock?** — built (task app-sync/01 · crates/vault-core/src/sync/runner.rs; SyncRunner::rounds docs)
  The brief says the skip must not set an error status; whether the shell hears about it is open. Shells see the next round that runs.
  - [x] Nothing on rounds(): the status stays as it was and the round is retried after the backoff _(recommended, built)_
  - [ ] Send a distinct 'skipped' result on rounds()
  - [ ] Other:

- [ ] **A3. Which storages grant the sync lock without one of their own?** — built (task app-sync/01 · crates/vault-core/src/vault/fs/mod.rs (Fs::sync_lock default))
  The brief says memory and web filesystems grant it in process; implemented as the trait's default so StoreFs and MirrorFs (outside this task's paths) need no change.
  - [x] Server store and browser storage grant it by the Fs trait's default (the browser's tabs get a Web Lock in step 9); MemoryFs holds it in process; NativeFs uses a kernel lock _(recommended, built)_
  - [ ] Every storage implements its own lock
  - [ ] Other:

- [ ] **A4. A push refused with 403 (a viewer's local edit) now shows "Access lost", which says the vault was removed or unshared** — built (crates/vault-core/src/sync/client.rs:443)
  Review (behaviour): `locked_round` maps any `TransportError::Forbidden` to `SyncStatus::AccessLost`. The round never skips its push based on the learned role (`state.role` is only used for AGENTS.md). Take a viewer member, or a viewer agent token used by the CLI, whose folder has a local edit made outside the app. The pull succeeds, then `POST changes` is refused by `caller.authorize(Action::Write)` with 403, and the vault shows "Access lost" with Disconnect offered (app-sync §3.4). The same round has just read the vault, so access was not lost. R-3.4.26 defines access lost as "the vault was removed or is no longer shared to the token", and nothing in the spec, decisions or proposal covers a refused write by a member who can still read. Since the error is not retried, the runner also stops its 5-minute rounds. Before this change the same case showed `Error`.
  - [x] Option 2: map Forbidden to AccessLost only when a read request is refused. Treat a 403 on push after the round's pull succeeded as an Error that says the vault is read-only for this account or token, with a test for a viewer that has a local edit. _(recommended, built)_
  - [ ] Current: any 403/404, including a refused push, is Access lost
  - [ ] Access lost only when a read (role, changes, manifest, blob) is refused; a 403 on push after a successful pull is an Error ('this vault is read-only for you'), or the push is skipped for a known viewer role
  - [ ] Skip pushing entirely when the stored role is viewer, report the local edits as not synced, and keep Synced status
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/client.rs", "lens": "behaviour", "title": "A push refused with 403 (a viewer's local edit) now shows \"Access lost\", which says the vault was removed or unshared", "unit": "vault-core-sync"} -->

- [ ] **A6. Signing in again to a server this computer is already signed in to: what happens to the earlier sign-in?** — built (task app-sync/03 · crates/vault-core/src/sync/account/api.rs (sign_in), for the app and `allmend login` alike; docs/SPEC.md R-3.4.32)
  `allmend login` used to replace silently. The proposal says one account per server per device but not what a second sign-in does.
  - [x] Replace it, and revoke the earlier token on the server, so no device is left behind (one account per server per device, §Q9) _(recommended, built)_
  - [ ] Refuse with 'already signed in; sign out first'
  - [ ] Replace it locally and leave the old token on the server
  - [ ] Other:

- [ ] **A7. Sign-out while the server can't be reached: what happens?** — built (task app-sync/03 · crates/vault-core/src/sync/account/api.rs (sign_out); docs/SPEC.md R-3.4.32)
  §3.1 says sign-out calls POST /auth/logout and then deletes the keychain entry; §3.10 lists sign-in, not sign-out, among the things that need the server.
  - [x] Forget the token here anyway and report serverTold=false; the device stays in the account's list until it is revoked from another device _(recommended, built)_
  - [ ] Refuse to sign out while offline
  - [ ] Forget it here and retry the server's logout later
  - [ ] Other:

- [ ] **A8. Once a self-signed certificate is pinned for a server, what if that server later shows a certificate the OS trusts?** — built (task app-sync/03 · app/src-tauri/src/accounts/tls.rs (Verifier::verify_server_cert); docs/SPEC.md R-3.4.33)
  §3.11 says the accepted fingerprint 'is the only certificate that server is trusted with'. Moving to Let's Encrypt then needs one accept or a forget in Settings.
  - [x] It warns as 'changed' with both fingerprints, like any other certificate (the pin is the only certificate that server is trusted with) _(recommended, built)_
  - [ ] Accept any OS-trusted certificate silently even with a pin set
  - [ ] Other:

- [ ] **A9. Revoke on this computer's own row in the device list: what happens?** — built (task app-sync/03 · app/src-tauri/src/accounts/mod.rs (accounts_revoke_device))
  §3.1 says the own device 'is marked and offers Sign out instead'. That is UI; the shell had to do something when called for it.
  - [x] It signs out, exactly as Sign out does _(recommended, built)_
  - [ ] Refuse it in the shell and leave it to the UI to offer Sign out
  - [ ] Other:

- [ ] **A10. Should the CLI also honour the certificate pinned by the app?** — built (task app-sync/03 · crates/vault-cli/src/remote.rs (http); docs/decisions/2026-12-21-the-desktop-app-checks-server-certificates-with-its-own-rust.md)
  The pin lives in the shared accounts.json. §3.11 calls the app stricter than the CLI and says nothing about the CLI reading pins.
  - [x] No: the CLI keeps the OS trust store only (R-3.3.62), so `allmend sync` can't reach a self-signed server the app pinned until the headless-sync proposal adds the warning to the CLI _(recommended, built)_
  - [ ] Yes: the CLI trusts the pinned fingerprint from accounts.json too
  - [ ] Other:

- [ ] **A11. Sign-out with a locked keychain reports success and 'server told' while the token stays in the keychain and valid on the server** — built (crates/vault-core/src/sync/account/api.rs:338)
  Review (behaviour): When the keychain does not answer at sign-out and accounts.json lists a sign-in for the server, should sign-out fail and keep the sign-in, or forget it locally anyway? On a Linux machine with no Secret Service, a listed account whose token is in neither store can only be signed out once the keychain answers delete.
  - [x] Fail with `io` (KeychainUnavailable) and keep the sign-in until the keychain answers _(recommended, built)_
  - [ ] Forget accounts.json's entry anyway and report serverTold false
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/account/api.rs", "lens": "behaviour", "title": "Sign-out with a locked keychain reports success and 'server told' while the token stays in the keychain and valid on the server", "unit": "vault-core-sync"} -->

- [ ] **A12. A token the server issued is neither kept nor revoked when keeping it fails** — built (crates/vault-core/src/sync/account/api.rs:317)
  Review (behaviour): A sign-in may fail after the server issued its token: the token cannot be stored, or accounts.json cannot be updated. Should the new token be revoked, and should the earlier one be revoked too when the store no longer holds it?
  - [x] Revoke the new token, and the earlier one if this computer no longer holds it (no device left behind) _(recommended, built)_
  - [ ] Revoke nothing and leave both tokens listed in Devices
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/account/api.rs", "lens": "behaviour", "title": "A token the server issued is neither kept nor revoked when keeping it fails", "unit": "vault-core-sync"} -->

- [ ] **A13. How do signed out and access lost travel to the UI?** — built (task app-sync/04 · app/src-tauri/src/sync/status.rs; app/src/core/types.ts SyncStatus; docs/SPEC.md R-3.4.35)
  The UI's SyncStatusIndicator and fakeCore (outside this task's paths) only know local/synced/syncing/offline/error, so new states would break them until the UI task.
  - [x] As state offline with pending and reason signedOut|accessLost _(recommended, built)_
  - [ ] As separate states signedOut and accessLost
  - [ ] Other:

- [ ] **A14. Which server gets an internal client error from the desktop app?** — built (task app-sync/04 · app/src-tauri/src/sync/mod.rs report_target; docs/SPEC.md R-3.8.18 (marked assumed 2026-12-21))
  §3.12 says 'when the vault's server is known and signed in', but the reportError port carries no vault.
  - [x] The server of the first open vault on a server this computer is signed in to, else the local log _(recommended, built)_
  - [ ] Every signed-in server
  - [ ] Only the local log until the UI passes the vault
  - [ ] Other:

- [ ] **A15. Should Upload show 'Uploading N of M files'?** — built (task app-sync/04 · app/src-tauri/src/sync/mod.rs sync_upload)
  §3.2 marks it a convention. Showing progress needs progress callbacks out of SyncClient's round.
  - [x] Not built: the upload is one round and shows syncing _(recommended, built)_
  - [ ] Report batch progress from the round
  - [ ] Other:

- [ ] **A16. How is a wake of the computer detected?** — built (task app-sync/04 · app/src-tauri/src/sync/status.rs woke, sync/mod.rs watch_wakes)
  The proposal says Tauri has no sleep/wake event (verify). Not checked against Tauri's docs here.
  - [x] A 15 s timer tick whose wall clock moved more than 30 s further than it waited _(recommended, built)_
  - [ ] A platform sleep/wake API per OS
  - [ ] Other:

- [ ] **A17. Which trace does the event stream use?** — built (task app-sync/04 · crates/vault-core/src/sync/http.rs events())
  The stream outlives rounds, and §3.12 only names per-round traces.
  - [x] A fresh trace of its own per stream _(recommended, built)_
  - [ ] The current round's trace
  - [ ] Other:

- [ ] **A18. What happens to an Open from server whose download succeeded but whose mount failed?** — built (task app-sync/04 · app/src-tauri/src/sync/mod.rs sync_open/undo_open)
  Never-lose-an-edit and never-delete-user-files favour keeping it.
  - [x] The downloaded vault stays in the folder; only a failure before or during the first sync removes the .allmend it made (and only if that is all the folder holds) _(recommended, built)_
  - [ ] Remove everything that was downloaded
  - [ ] Other:

- [ ] **A19. Is the two-replica smoke run a test in the database test harness, or a `deploy/smoke.sh` run of the image under docker compose?** — built (task app-sync/13 · crates/allmend-server/tests/db/cases/replicas.rs two_replicas_behind_a_proxy_lose_nothing; deploy/README.md "Several replicas")
  §3.18 asks for a smoke run with two replicas behind a round-robin proxy. The Makefile is outside this task. The app-sync e2e journeys (desktop and web) against two replicas depend on other tasks.
  - [x] A case in crates/allmend-server/tests/db (real Postgres and SeaweedFS, two in-process replicas behind a round-robin TCP proxy that passes over a down replica, one replica stopped and restarted mid-run) _(recommended, built)_
  - [ ] deploy/smoke.sh plus a compose file with Postgres, two allmend-server image replicas and a proxy container, run by `make smoke`
  - [ ] Other:

- [ ] **A20. How long is a remote MCP session kept in the database for other replicas to take over?** — built (task app-sync/13 · docs/SPEC.md R-3.13.9 (marked convention); crates/allmend-server/src/db/mcp.rs)
  rmcp only touches the database when it takes a session over, so the time counts from creation or the last take-over.
  - [x] 7 days after it was made or last taken over, then 404 and the client starts a new session (MCP_SESSION_KEEP_SECS) _(recommended, built)_
  - [ ] Tie it to [mcp] idle_secs (15 minutes)
  - [ ] Never expire, only on DELETE
  - [ ] Other:

- [ ] **A21. Should the server copy's MCP history (`.allmend/local/`) also live in the database on SQLite, a single process?** — built (task app-sync/13 · crates/allmend-server/src/mcp/fs.rs; docs/SPEC.md R-3.13.2)
  Before this, history was lost when a vault's in-memory copy was evicted or the server restarted. Users see this only as undo now working after a restart.
  - [x] Yes, one code path for both: remote MCP undo and claim holds now survive a server restart _(recommended, built)_
  - [ ] No, keep it in memory on SQLite and put it in the database on Postgres only
  - [ ] Other:

- [ ] **A22. E9: a client error's free-text `detail` (possibly note paths or content) goes into the server operator's error log** — built (crates/allmend-server/src/http/client_errors.rs:235)
  Review (security): R-3.8.18 says each report is logged with its `detail`. CLAUDE.md's rule says 'No secrets or personal data in logs'. Before this change, an internal error's text (decision 2026-11-27) only went to the desktop shell's own local log, on the user's machine. Now the same text goes to the sync server, and on SaaS that means the operator's log pipeline. An internal error from the core can easily include a vault path or a fragment of a note, for example 'cannot parse Health/Therapy with Dr Meier.md line 3: ...'. That would put a user's private note titles or text into the operator's logs, kept and searched by people who are not members of the vault. The spec settles that `detail` is logged. Neither the spec nor the decision considers that the log now leaves the user's machine, and the two written rules conflict.
  - [x] Option 2: the error-level line carries only the bounded identifiers and the trace id, and `detail` is logged at debug level. This is the more restrictive option, it can be loosened later, and the trace id still links the report to the app's local log, which keeps the full detail. _(recommended, built)_
  - [ ] Log `detail` at error level as sent (current behaviour, as R-3.8.18 is written)
  - [ ] Log the error line with code, operation, platform, app_version, device and trace id only, and `detail` at debug level (off by default), so operators opt in
  - [ ] Keep logging `detail`, but require the app to strip vault paths and note text from it before sending (the server cannot verify this)
  - [ ] Drop `detail` from the server entirely; it stays in the app's local log, linked by the trace id
  - [ ] Other:
  <!-- review: {"file": "crates/allmend-server/src/http/client_errors.rs", "lens": "security", "title": "E9: a client error's free-text `detail` (possibly note paths or content) goes into the server operator's error log", "unit": "vaultd-http"} -->

- [ ] **A23. The client_errors metric uses the client-chosen `code` as a label, so any signed-in device can create unbounded metric series** — built (crates/allmend-server/src/telemetry.rs:290)
  Review (security): R-3.8.18 counts allmend_server.client_errors by `platform` and `code`. `code` is any 1 to 64 character identifier the app sends (client_errors.rs is_identifier), and HttpMetrics::client_error passes it straight through as a label. A user, or a script with a device token, can send a new code every report. That is 20 at once, then 10 a minute per device, and each login makes a new device with a fresh bucket, so each report becomes a new time series in the server's meter and in the operator's metrics backend. Labels are otherwise bounded (`platform` is checked against a fixed list; R-3.8.14 keeps ids out of labels). The spec says to count by `code` but does not say whether that set is open. Bounding it changes what the metric shows, so the owner should decide.
  - [x] Label only the known codes and map anything else to `other`. Keep the exact code in the one error log line, and update R-3.8.18 to name the set. _(recommended, built)_
  - [ ] Keep as is: any valid identifier the client sends becomes a `code` label value
  - [ ] Label only the app's known error codes (e.g. internal, plus a short list in one shared place) and count every other code as `other`; the full code stays in the log line
  - [ ] Drop `code` from the metric and count by `platform` only
  - [ ] Other:
  <!-- review: {"file": "crates/allmend-server/src/telemetry.rs", "lens": "security", "title": "The client_errors metric uses the client-chosen `code` as a label, so any signed-in device can create unbounded metric series", "unit": "vaultd"} -->

- [ ] **A24. A file that both a local agent and the person (or a second agent, or an outside program) changed since it last synced: whose change is it on the server?** — built (task app-sync/14 · crates/vault-core/src/sync/attribution.rs (SyncClient::attribute, chain_agent); docs/SPEC.md R-3.4.27 (marked assumed 2026-12-22))
  §3.17 says a pushed change carries its actor but not what happens when one file holds several actors' edits; a push is per file, so one actor has to be chosen.
  - [x] The person's, pushed as the device's own (built): the device vouches only for what is the agent's alone _(recommended, built)_
  - [ ] The agent's, if the agent wrote it last
  - [ ] Split by line ranges (not possible with whole-file ops)
  - [ ] Other:

- [ ] **A25. How does a change record who vouched for an agent?** — built (task app-sync/14 · crates/vault-core/src/sync/wire.rs Change (unchanged); docs/SPEC.md R-3.9.14; decision 2026-12-22-a-device-vouches-for-its-agents-…)
  The proposal says the server records the device and the device's user as who vouched. A new field would break Change struct literals in crates/vault-store tests, outside this task's paths; clients cannot yet look up another user's device name to show 'on Sam's laptop'.
  - [x] Through the change's existing `device` field: an `agent:` change with a device was vouched for by that device, and the server knows its user (built) _(recommended, built)_
  - [ ] A new optional `vouched_by: user:<id>` field in the change
  - [ ] Other:

- [ ] **A26. Under which spelling is an agent's push recorded when its writes used different letter cases (agent:claude, then agent:Claude)?** — built (task app-sync/14 · crates/vault-core/src/sync/attribution.rs chain_agent; docs/SPEC.md R-3.4.27)
  R-3.3.88 treats the spellings as one agent, but the wire actor needs one spelling.
  - [x] The newest write's spelling (built) _(recommended, built)_
  - [ ] The spelling in config.toml's [agents.<name>]
  - [ ] Lower case
  - [ ] Other:

- [ ] **A27. A file that existed before the agent changed it but has never synced (a new vault's starter files): whose change is its first push?** — built (task app-sync/14 · crates/vault-core/src/sync/attribution.rs)
  Such a file has no base, so the history chain reaches the System or app write that created it.
  - [x] The person's (built): its first version was not the agent's _(recommended, built)_
  - [ ] The agent's, if the agent wrote it last
  - [ ] Other:

## Settled

- A5. Task app-sync/02 has to write the callout's local text into the sync merge's history record, but the code that builds that record is outside the task's owns. Can the task also own crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs, or should it be built without the record for now? → (a, recommended) Add crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs to the task's owns. In client.rs, `let note = MergeNote { resolutions: …, dropped_duplicates: … }` (about line 1278) becomes `let note = MergeNote::of(&merged);`. vault/tests.rs::losing_due gets `..MergeNote::default()`. Task 01 is built, and no other building task owns either file now. (changed from what was built) (agent, 2026-12-22) → docs/decisions/2026-12-22-task-app-sync-02-also-owns-the-sync-client-s-merge-record-ca.md (task app-sync/02)
