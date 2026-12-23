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
  The proposal says Tauri has no sleep/wake event (verify). Checked 2026-12-23 (task app-sync/16) in the locked Tauri's source (tauri 2.12.7 src/app.rs, tauri-runtime 2.12.4 src/window.rs): `WindowEvent::Suspended`/`Resumed` are mobile-only, "Linux / macOS / Windows: Unsupported", so there is none on the desktop; decision 2026-12-23-app-sync-s-last-conventions-….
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

- [ ] **A28. What should Keep both do with a task-title conflict?** — built (task app-sync/02 · crates/vault-core/src/merge/callout.rs (plan, Keep::Both for Title); docs/SPEC.md R-3.6.24 (marked assumed 2026-12-22))
  The proposal says Keep both turns the quote into plain text below. For a title conflict the quote is a whole task line, so unquoting it makes a subtask with a duplicate @id. The remote's other fields were already merged into the task line.
  - [x] Write the remote title as a description line under the task (built) _(recommended, built)_
  - [ ] Unquote the remote task line as it is: it becomes a subtask with the same @id
  - [ ] Refuse Keep both for title conflicts
  - [ ] Other:

- [ ] **A29. Should conflicts written when a save from the app is merged onto a newer version of the note (R-3.10.6, replay) also keep their local text in history?** — built (task app-sync/02 · crates/vault-core/src/session/access.rs (write_note, replay_one, unchanged); docs/SPEC.md R-3.6.24 (marked assumed 2026-12-22))
  The brief only covers the sync merge's record. Recording app-save merges would also put losing values into those records and change what the Changes feed shows for them.
  - [x] No record for now, so Keep theirs is off for their text conflicts (built) _(recommended, built)_
  - [ ] Write those merges with a merge record too, so Keep theirs works for them
  - [ ] Other:

- [ ] **A30. Should Conflict's new fields be required in the app's types?** — built (task app-sync/02 · app/src/core/types.ts (Conflict: kind, line, keep_theirs, copy))
  The core always sends these fields. tsc -b fails if they are required, because app/src/test/demoData.ts builds a Conflict without them.
  - [x] Optional in types.ts until the shell's demo data carries them (built) _(recommended, built)_
  - [ ] Required now, which means editing app/src/test/demoData.ts (outside this task)
  - [ ] Other:

- [ ] **A31. What should Keep both do for a conflict copy of a binary file?** — built (task app-sync/02 · crates/vault-core/src/session/conflicts.rs (resolve_copy))
  The proposal offers only two choices for binary copies. If both files were left, the copy would still be listed as a conflict because it is recognised by its name.
  - [x] Refuse it as invalid: the card offers Keep this version and Delete the copy (built) _(recommended, built)_
  - [ ] Leave both files and treat the conflict as handled
  - [ ] Other:

- [ ] **A32. What should be shown for who, when and the local text when history has no record of the merge?** — built (task app-sync/02 · crates/vault-core/src/session/conflicts.rs (found_in, last_writer); crates/vault-core/src/merge/callout.rs (mine_text))
  The app's ConflictCard needs a non-null actor and time, and app/src/shell is outside this task's paths. The local text shown is only a hint; Keep theirs stays off in this case.
  - [x] The note's last change for who and when, and the lines right above the callout up to a blank line as the local text (built) _(recommended, built)_
  - [ ] Leave who, when and the local text empty, which would make those fields nullable in the API
  - [ ] Other:

- [ ] **A33. Keep mine and Keep theirs leave the blank line the merge added after the callout, so a paragraph becomes two paragraphs** — built (crates/vault-core/src/merge/callout.rs:392)
  Review (behaviour): The merge adds a blank line after a callout when the next line is not blank (`Out::after_callout`), so the next line is not read as part of the quote. Keep mine removes only the callout span. `booked\n> [!conflict]…\n> cancelled\n\nOutro\n` becomes `booked\n\nOutro\n`, although neither side had a blank line there. The paragraph is split in two, or a tight list becomes loose. The property test pins this behaviour (`Keep::Mine` must equal the text before the callout followed by `after`). The file alone cannot tell whether the blank line came from the merge or from the user.
  - [x] Record in the merge record whether a separator was added, and remove it on Keep mine or Keep theirs while the record matches _(recommended, built)_
  - [ ] Leave the blank line (current)
  - [ ] Remove a following blank line when the lines before the callout and after the blank line are both non-blank
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/merge/callout.rs", "lens": "behaviour", "title": "Keep mine and Keep theirs leave the blank line the merge added after the callout, so a paragraph becomes two paragraphs", "unit": "vault-core-merge"} -->

- [ ] **A34. On a conflict copy's card, what does Keep this version keep?** — built (task app-sync/05 · app/src/shell/ConflictCard.tsx (the copy card); docs/SPEC.md R-3.6.24)
  §3.5 names the two buttons of a copy's card but not which version "this" is; the core's resolve_conflict takes theirs as the copy's content and mine as deleting the copy.
  - [x] The copy's content, which replaces the file; Delete the copy keeps the file as it is _(recommended, built)_
  - [ ] The file in place, the copy deleted (with a second button to put the copy's content in place)
  - [ ] Other:

- [ ] **A35. Should Sign out in the desktop app ask first when the server's vaults have edits waiting?** — built (task app-sync/05 · app/src/shell/settings/Accounts.tsx (AccountRow, Sign out))
  §Q6 asks first on the web, where a wiped browser loses waiting edits; on the desktop they stay in the folder's sync state and are pushed after the next sign-in (R-3.4.35).
  - [x] No: the files and the waiting edits stay, so it signs out at once _(recommended, built)_
  - [ ] Yes, as on the web, naming how many edits wait
  - [ ] Other:

- [ ] **A36. Does Disconnect ask first?** — built (task app-sync/05 · app/src/shell/settings/VaultSync.tsx (DisconnectDialog); docs/SPEC.md R-3.6.170)
  §3.2 settles what Disconnect does, not whether it asks. Connecting the vault again later goes through Link's file check, so an accidental Disconnect costs more than a click.
  - [x] Yes: a dialog says every file stays and the server vault is untouched _(recommended, built)_
  - [ ] No: it disconnects at once
  - [ ] Other:

- [ ] **A37. Is the sidebar's sync indicator a button whose popover lists every open vault, those on this device only too?** — built (task app-sync/05 · app/src/shell/SyncStatusIndicator.tsx; docs/SPEC.md R-3.6.9)
  §3.4 says a click opens a popover per vault, not whether the indicator is clickable with no vault on a server. Turning it into a button only once a vault is on a server would replace its live region at that moment.
  - [x] Yes, whenever the vaults are known: the status element stays the same as states change _(recommended, built)_
  - [ ] Only once a vault is on a server
  - [ ] Other:

- [ ] **A38. What does Upload show while the first upload runs?** — built (task app-sync/05 · app/src/shell/settings/VaultSync.tsx (ServerVaultDialog))
  §3.2 names "Uploading N of M files" from the round's batches as a convention, but the shell's sync_upload and its status events (step 5) carry no batch progress; adding them is app/src-tauri work outside this task.
  - [x] "Uploading…" on the dialog's button, then the vault's own state (Syncing, Synced) from the shell's events _(recommended, built)_
  - [ ] "Uploading N of M files", once the shell sends the round's progress
  - [ ] Other:

- [ ] **A39. On a conflict copy's card, what does Keep this version keep?** — built (task app-sync/05 · app/src/shell/ConflictCard.tsx (the copy card); docs/SPEC.md R-3.6.24; docs/assumptions/app-sync.md#a34)
  §3.5 names the two buttons but not which version "this" is. In the core, theirs means the copy's content and mine means deleting the copy.
  - [x] The copy's content, which replaces the file; Delete the copy keeps the file as it is _(recommended, built)_
  - [ ] The file in place, with the copy deleted (and a second button to put the copy's content in place)
  - [ ] Other:

- [ ] **A40. Should Sign out in the desktop app ask first when the server's vaults have edits waiting?** — built (task app-sync/05 · app/src/shell/settings/Accounts.tsx (AccountRow); docs/SPEC.md R-3.6.169; docs/assumptions/app-sync.md#a35)
  §Q6 asks first on the web, where clearing the browser loses waiting edits; on the desktop they stay in the folder's sync state.
  - [x] No: the files and waiting edits stay and are sent after the next sign-in, so it signs out at once _(recommended, built)_
  - [ ] Yes, as on the web, naming how many edits wait
  - [ ] Other:

- [ ] **A41. Does Disconnect ask first?** — built (task app-sync/05 · app/src/shell/settings/VaultSync.tsx (DisconnectDialog); docs/SPEC.md R-3.6.170; docs/assumptions/app-sync.md#a36)
  §3.2 says what Disconnect does but not whether it asks. Connecting again later goes through Link's file check.
  - [x] Yes: a dialog says every file stays and the server vault is untouched _(recommended, built)_
  - [ ] No: it disconnects at once
  - [ ] Other:

- [ ] **A42. Is the sidebar's sync indicator a button whose popover lists every open vault, including those on this device only?** — built (task app-sync/05 · app/src/shell/SyncStatusIndicator.tsx; docs/SPEC.md R-3.6.9; docs/assumptions/app-sync.md#a37)
  §3.4 says a click opens a popover per vault, but not whether the indicator is clickable when no vault is on a server.
  - [x] Yes, whenever the vaults are known, so its status element stays the same as states change _(recommended, built)_
  - [ ] Only once a vault is on a server, which replaces the live region at that moment
  - [ ] Other:

- [ ] **A43. What does Upload show while the first upload runs?** — built (task app-sync/05 · app/src/shell/settings/VaultSync.tsx (ServerVaultDialog); docs/assumptions/app-sync.md#a38)
  §3.2 names "Uploading N of M files" as a convention, but the shell's sync_upload and status events carry no progress, and adding it is app/src-tauri work outside this task.
  - [x] "Uploading…" on the dialog's button, then the vault's own state from the shell's status events _(recommended, built)_
  - [ ] "Uploading N of M files", once the shell sends the round's progress
  - [ ] Other:

- [ ] **A44. How is a claim refused while offline or signed out?** — built (task app-sync/06 · app/src-tauri/src/sync/claims.rs; app/src/shell/errors.ts; app/src/core/errors.ts)
  The spec doesn't say how the refusal is carried. vault-core is outside this task's paths, so the shell marks the error with a field instead of a new core refusal kind.
  - [x] As `unavailable` with field `server` (other unconfirmed outcomes: field `sync`), worded in the app _(recommended, built)_
  - [ ] As a new `Refusal::Offline` kind in vault-core
  - [ ] Other:

- [ ] **A45. What do the claim refusals say?** — built (task app-sync/06 · app/src/i18n/locales/*.json error.claimOffline, error.claimNotConfirmed, error.claimUnconfirmable; docs/SPEC.md R-3.6.70 (marked assumed))
  The proposal says an offline claim is refused but gives no wording.
  - [x] "You can't take or release this task while offline: the sync server has to confirm it first. Nothing was changed." / "The sync server didn't confirm this, so nothing was changed. Try again in a moment." / an unconfirmable-claim text _(recommended, built)_
  - [ ] Other wording
  - [ ] Other:

- [ ] **A46. Does `assign:me` typed into a view's or query block's text mean the account's handle in a synced vault?** — built (task app-sync/06 · docs/SPEC.md R-3.6.68 (marked assumed); app/src/shell/views/TaskSection.tsx)
  §Q7 makes the handle the app's person. Making `me` mean the handle in query text would need a core change outside this task.
  - [x] No: only the task list's "Me" filter asks for the handle; `assign:me` in text still matches nobody _(recommended, built)_
  - [ ] Yes: the core resolves `me` to the app's handle
  - [ ] Other:

- [ ] **A47. How are other people named in Changes?** — built (task app-sync/06 · app/src-tauri/src/sync/people.rs; app/src/shell/changes/describe.tsx)
  §3.7 says "handle or email". The members list shows email only to owners, so the handle is the name everyone can see.
  - [x] By their member handle; another person's device is shown as that person, because the server records pushes as user:<id> _(recommended, built)_
  - [ ] By email (only owners can see emails)
  - [ ] Other:

- [ ] **A48. When the open vaults have different handles, what does the "Me" filter do?** — built (task app-sync/06 · app/src/shell/syncPeople.tsx meOver; TaskSection.tsx)
  Only possible with vaults on different servers or accounts. The spec doesn't cover it.
  - [x] It isn't offered _(recommended, built)_
  - [ ] It is offered per vault, each matching that vault's handle
  - [ ] Other:

- [ ] **A49. When are the people's names loaded again?** — built (task app-sync/06 · app/src/shell/syncPeople.tsx)
  Names rarely change; loading on every round would add three requests per round.
  - [x] When the vault opens, and each time its sync status turns synced _(recommended, built)_
  - [ ] On every sync round or event
  - [ ] Other:

- [ ] **A50. "Take this" on a task without an @id can claim a different task once the server's version is pulled** — built (app/src-tauri/src/sync/claims.rs:143)
  Review (behaviour): Which check should decide that the task a claim named by its line has not changed after the pull? A full-line match also refuses when another device has claimed that same task, because its tokens change. The journey expects that case to be refused as 'held, by sam'.
  - [x] Compare the task's title (the line without its tokens). An inserted or renamed task is refused as a conflict ('changed somewhere else, try again'). Another device's claim of the same task is refused naming who holds it. _(recommended, built)_
  - [ ] Compare the full line, as vault-mcp's claim_at does. Any change to the line, including another device's claim, becomes a conflict.
  - [ ] Other:
  <!-- review: {"file": "app/src-tauri/src/sync/claims.rs", "lens": "behaviour", "title": "\"Take this\" on a task without an @id can claim a different task once the server's version is pulled", "unit": "app-shell"} -->

- [ ] **A51. After switching accounts on the same server, claims assign the previous account's handle** — built (app/src-tauri/src/sync/people.rs:181)
  Review (behaviour): When a different account is signed in to the server, should the kept handle be dropped? And should it also be dropped while the computer is simply signed out?
  - [x] Drop the kept handle only when a different account is signed in than the one it was saved for. While signed out, the kept handle still shows, which is display only, since a claim needs the server. _(recommended, built)_
  - [ ] Drop the kept handle whenever its account is not the one signed in, signed out included.
  - [ ] Other:
  <!-- review: {"file": "app/src-tauri/src/sync/people.rs", "lens": "behaviour", "title": "After switching accounts on the same server, claims assign the previous account's handle", "unit": "app-shell"} -->

- [ ] **A52. How does the web app know a server serves it, so it offers Accounts and sync?** — built (task app-sync/07 · app/src/runtime.ts servedByServer; docs/SPEC.md R-3.12.8)
  §Q2 says the web app syncs only with its own server, but serving the web build from allmend-server is not built yet (§3.13), so nothing yet says how the page knows.
  - [x] GET /healthz answers {"status":"ok"}; when nothing answers, go by whether it did on an earlier visit in this browser (localStorage) _(recommended, built)_
  - [ ] A build-time flag set when allmend-server bundles the web build
  - [ ] Always assume a server and show errors when there is none
  - [ ] Other:

- [ ] **A53. What device name does a browser sign in as when the user gives none?** — built (task app-sync/07 · app/src/platform/webAccounts.ts browserDeviceName; docs/SPEC.md R-3.12.8)
  The desktop defaults to the host name, which a page can't read. The dialog's placeholder still says "This computer's name".
  - [x] The browser and the system from the user agent, in English ("Firefox on Linux") _(recommended, built)_
  - [ ] A fixed word such as "Browser"
  - [ ] Require the user to type a name
  - [ ] Other:

- [ ] **A54. Open from server on the web (§Q25): how does the user reach a server vault?** — built (task app-sync/07 · app/src/shell/settings/VaultSync.tsx; app/src/core/wasm.ts openServerVault; docs/SPEC.md R-3.12.12)
  §Q25 recommends listing every server vault after sign-in and downloading the chosen one into a new OPFS folder. I reused the desktop dialog instead of adding a new screen.
  - [x] The existing Open from server dialog lists the account's server vaults; choosing one downloads it into the browser's storage with no folder picked _(recommended, built)_
  - [ ] Signing in automatically lists and opens every server vault
  - [ ] Other:

- [ ] **A55. Does a server vault opened in the browser open again on the next visit, and what happens to its files when it is closed?** — built (task app-sync/07 · app/src/core/webStorage.ts rememberServerVault; app/src/core/wasm.ts closeVault; docs/SPEC.md R-3.12.12)
  This follows how the browser-storage vault is remembered today (R-3.6.29). The spec doesn't say what to do with a server vault's local copy.
  - [x] It reopens on every visit until closed; closing keeps its files in the browser's storage, and opening it again later catches up from there _(recommended, built)_
  - [ ] Closing removes its downloaded files from the browser's storage
  - [ ] Every server vault the account has opens on each visit
  - [ ] Other:

- [ ] **A56. Should a web build that no server serves still say "Connecting to a sync server comes in a later version"?** — built (task app-sync/07 · app/src/shell/views/SettingsView.tsx settings.serverLater; docs/SPEC.md R-3.6.169; docs/spec/06-ux.md)
  Now that web sync exists, the sentence is slightly off for a statically hosted build. Changing it is a user-visible wording choice.
  - [x] Keep the existing sentence for a web build no server serves _(recommended, built)_
  - [ ] Write new copy, such as "This copy of the app has no sync server", in all 12 locales
  - [ ] Other:

- [ ] **A57. Signing out when the server answers 401 (this browser is already signed out there): is that reported as "the server was told"?** — built (task app-sync/07 · app/src/core/webServer.ts signOut)
  The desktop warns when the server couldn't be reached. After a 401 the device is already revoked there.
  - [x] Yes: the server has no sign-in left to end, so no "stays in your account's list" warning _(recommended, built)_
  - [ ] No: report it as not told
  - [ ] Other:

- [ ] **A58. Signing out while the server is out of reach leaves the HttpOnly cookie, so the browser is signed in again on the next load** — built (app/src/core/webServer.ts:172)
  Review (security): Nothing in the spec or the decisions covers a web sign-out that cannot reach the server. The HttpOnly cookie cannot be cleared by script, so the browser would otherwise be signed in again on the next load.
  - [x] Keep a pending-logout flag in localStorage. While it is set the browser is signed out and uses the cookie for nothing. POST /auth/logout is sent first on the next start (session ask) or sign-in. The note reads: 'told the next time the app opens here and can reach it' _(recommended, built)_
  - [ ] Refuse to sign out while the server is out of reach
  - [ ] Current behaviour: signed out on this page only, and signed in again on the next load
  - [ ] Other:
  <!-- review: {"file": "app/src/core/webServer.ts", "lens": "security", "title": "Signing out while the server is out of reach leaves the HttpOnly cookie, so the browser is signed in again on the next load", "unit": "app-ui-core"} -->

- [ ] **A59. A picked folder linked by the desktop to another server is synced against this page's server with the other server's vault id** — built (app/src/core/webSync.ts:139)
  Review (behaviour): R-3.12.8 says not to sync a folder linked to another server, but it does not say what status such a folder shows.
  - [x] Show the vault's own state: offline, signed out of that server, with its edits waiting. Send no request _(recommended, built)_
  - [ ] A new status such as 'syncs with another server', which needs new copy in 12 locales
  - [ ] Other:
  <!-- review: {"file": "app/src/core/webSync.ts", "lens": "behaviour", "title": "A picked folder linked by the desktop to another server is synced against this page's server with the other server's vault id", "unit": "app-ui-core"} -->

- [ ] **A60. A 5xx from /healthz while the server is down counts as "no server" and erases the remembered flag, so server vaults vanish during an outage** — built (app/src/runtime.ts:34)
  Review (behaviour): Which /healthz answers mean 'nothing answers', so the app falls back to the remembered flag.
  - [x] Fall back on a 5xx, 408, 429 or no answer. Treat a 2xx without the server's body, or a 404, as not served _(recommended, built)_
  - [ ] Fall back only when no network answer comes at all (the current behaviour)
  - [ ] Other:
  <!-- review: {"file": "app/src/runtime.ts", "lens": "behaviour", "title": "A 5xx from /healthz while the server is down counts as \"no server\" and erases the remembered flag, so server vaults vanish during an outage", "unit": "app-ui"} -->

- [ ] **A61. App start waits on the /healthz probe, with no timeout, before anything else loads** — built (app/src/runtime.ts:54)
  Review (performance): How long the app start waits for the /healthz probe before it uses the remembered flag.
  - [x] 3 s, run alongside the storage check _(recommended, built)_
  - [ ] No timeout (the current behaviour)
  - [ ] A longer limit such as 10 s
  - [ ] Other:
  <!-- review: {"file": "app/src/runtime.ts", "lens": "performance", "title": "App start waits on the /healthz probe, with no timeout, before anything else loads", "unit": "app-ui"} -->

- [ ] **A62. Open from server now wipes a disconnected server vault's folder, losing its local edits** — built (app/src/core/wasm.ts:497)
  Review (behaviour): R-3.12.12 does not say what Open from server does with a server vault that was disconnected in this browser. Its folder has a config and no remote, and it may hold notes that exist nowhere else.
  - [x] Open the folder as it is: a local vault that keeps its notes and does not sync until the user links it _(recommended, built)_
  - [ ] Refuse with a message that sends the user to Link
  - [ ] Keep the current change's behaviour: clear the folder and download it again (this loses edits, against E13)
  - [ ] Other:
  <!-- review: {"file": "app/src/core/wasm.ts", "lens": "behaviour", "title": "Open from server now wipes a disconnected server vault's folder, losing its local edits", "unit": "app-ui-core"} -->

- [ ] **A63. Does the self-hosted compose stack serve the web app at / by default?** — built (task app-sync/08 · deploy/compose.yml, deploy/allmend-server.toml, deploy/README.md "The web app")
  The proposal says the server serves the web build at / (§3.13) and the web app syncs only with the server that serves it (§Q2 (a)). It doesn't say whether a fresh self-hosted install exposes the web app without the operator asking.
  - [x] Yes: the image ships the web build and compose.yml and the example config set [web] dir to it _(recommended, built)_
  - [ ] No: the image ships it, but the operator turns it on by adding [web] dir
  - [ ] Other:

- [ ] **A64. Should the server image ship a third-party notices file for the web app's npm packages (and the server's crates)?** — built (task app-sync/08 · deploy/allmend-server/Dockerfile (web stage and the runtime COPY))
  The image now distributes the npm code bundled into app/dist. The desktop bundles carry notices; the server image never has. This is a licensing question, so it is for the owner.
  - [x] Ship without, as the server binary ships today with only LICENSE and NOTICE _(recommended, built)_
  - [ ] Generate THIRD-PARTY-NOTICES.txt in the image build with cargo-about and app/scripts/notices.ts, as the desktop bundles do (R-3.6.145)
  - [ ] Other:

- [ ] **A65. What does Notes in the bottom bar do?** — built (task app-sync/09 · app/src/shell/layout/PhoneBar.tsx; docs/SPEC.md R-3.6.171)
  The answer to §Q26 lists Notes in the bar but doesn't say what it opens. The Notes page is only an "Open a note" message and the notes tree lives in the sidebar, so showing the tree on the page would put two trees on screen at once.
  - [x] Opens the drawer on its Notes tab (notes tree, Recent, bookmarks) and is marked current while a note is shown _(recommended, built)_
  - [ ] Goes to the Notes page, which on a phone shows the notes tree itself
  - [ ] Goes to the Notes page as it is now ("Open a note")
  - [ ] Other:

- [ ] **A66. How does a phone open on Today when tabs from an earlier visit are kept?** — built (task app-sync/09 · app/src/shell/layout/useLayout.tsx startLayout; docs/SPEC.md R-3.6.2)
  Section 06 says a phone opens to Today, and R-3.6.108 keeps the tabs on the device. Only a fresh start without a place in the address shows Today; a link or a reload keeps its place.
  - [x] Today is shown in the tab that was showing; the other kept tabs stay for a wider window _(recommended, built)_
  - [ ] Today opens in a new tab every time the app starts
  - [ ] A kept Today tab is shown if there is one, otherwise the showing tab goes to Today
  - [ ] The kept tabs are ignored on a phone
  - [ ] Other:

- [ ] **A67. What does swiping right on a task that is already done do?** — built (task app-sync/09 · app/src/shell/tasks/TaskListRow.tsx; docs/SPEC.md R-3.6.172)
  Section 06 says "swipe right to complete"; it says nothing about done tasks.
  - [x] Nothing: only an open task completes (a done row doesn't slide right) _(recommended, built)_
  - [ ] Reopens it, as its checkbox does
  - [ ] Other:

- [ ] **A68. Which day is "Next week" in the Reschedule choices?** — built (task app-sync/09 · app/src/shell/tasks/swipe.ts rescheduleDays; docs/SPEC.md R-3.6.172)
  Section 06 lists "today, tomorrow, next week, pick". The core's capture grammar already reads "next week" as the start of the next week.
  - [x] The first day of next week, by the vault's week start (as quick capture reads "next week") _(recommended, built)_
  - [ ] Seven days from today
  - [ ] Other:

- [ ] **A69. Do the phone and tablet Playwright profiles get their own projects?** — built (task app-sync/09 · app/src/test/e2e/phone.e2e.ts; app/src/test/e2e/fixtures.ts (touch option))
  The Makefile, which names the projects `make app-e2e-web` runs, is outside this task's paths.
  - [x] No: they are journeys in the existing web-chromium and web-webkit projects, run with touch on, so `make app-e2e-web` runs them unchanged _(recommended, built)_
  - [ ] Yes: new phone and tablet projects in playwright.config.ts, plus Makefile changes to run them
  - [ ] Other:

- [ ] **A70. Should the bar's More show a badge when something in the drawer needs attention (waiting decisions, conflicts)?** — built (task app-sync/09 · app/src/shell/layout/PhoneBar.tsx)
  The old menu button had no badge, and the spec doesn't ask for one on More.
  - [x] No badge: the counts stay on their items inside the drawer, as before _(recommended, built)_
  - [ ] A dot or count on More
  - [ ] Other:

- [ ] **A71. Do a vault's open invites count towards its member quota?** — built (task app-sync/11 · crates/allmend-server/src/db/quotas.rs members_left; docs/SPEC.md R-3.8.21)
  The proposal says only "quotas". Counting invites means an invite can't be handed out that would later fail on accept.
  - [x] Yes: members plus open, unexpired invites are counted when an invite is made; an accept counts members only _(recommended, built)_
  - [ ] No: only members count, so an invite can be made past the quota and refused on accept
  - [ ] Other:

- [ ] **A72. How is a passed quota answered?** — built (task app-sync/11 · crates/allmend-server/src/http/error.rs; app/src/core/webServer.ts; docs/SPEC.md R-3.8.21)
  The error code is a contract apps branch on. 403 is otherwise worded as "access lost" in the web app, so it is mapped separately.
  - [x] 403 quota_exceeded, with quota and limit in the problem body; the web app words it as a limit of the account _(recommended, built)_
  - [ ] 409 conflict
  - [ ] 422 validation_failed on a field
  - [ ] Other:

- [ ] **A73. Which quotas does [hosted] have?** — built (task app-sync/11 · crates/allmend-server/src/config.rs HostedConfig; docs/SPEC.md R-3.8.21)
  The spec names "quotas" without saying which ones.
  - [x] vaults_per_account and members_per_vault; no storage quota yet ([sync] max_blob_bytes caps a single file) _(recommended, built)_
  - [ ] Also a storage quota per account, which needs size accounting the store doesn't keep today
  - [ ] Other:

- [ ] **A74. What form does the invite link take?** — built (task app-sync/11 · crates/allmend-server/src/http/invites.rs invite_link; app/src/routing/routes.ts; docs/SPEC.md R-3.8.22)
  The proposal says only that "invite links carry the server's URL".
  - [x] <public_url>/#/settings?invite=<token>: opens the server's web app on Settings, token in the fragment _(recommended, built)_
  - [ ] <public_url>/join?token=<token>: a server route, so the token reaches server and proxy logs
  - [ ] An allmend:// deep link: needs desktop shell support
  - [ ] Other:

- [ ] **A75. Is the hosted door shown while no hosted service runs?** — built (task app-sync/11 · app/src/product.ts CLOUD; app/src/shell/settings/Accounts.tsx SignInDialog; docs/SPEC.md R-3.6.173)
  CLAUDE.md: claims must match what is built. A door to a service that doesn't exist would claim otherwise.
  - [x] No: CLOUD in app/src/product.ts is null, so the sign-in asks for an address straight away; setting it shows the two doors _(recommended, built)_
  - [ ] Show an Allmend Cloud door now, pointing at a URL that doesn't serve anything yet
  - [ ] Other:

- [ ] **A76. After joining by invite on the web, is the vault opened straight away?** — built (task app-sync/11 · app/src/shell/settings/Accounts.tsx JoinDialog; docs/SPEC.md R-3.6.174)
  Opening right away downloads the vault without asking.
  - [x] No: the dialog names the vault and points to Open from server under Vaults _(recommended, built)_
  - [ ] Yes: open it into the browser's storage at once
  - [ ] Other:

- [ ] **A77. Where does the desktop app accept invites and look up a server from an email or domain?** — built (task app-sync/11 · app/src/platform/accounts.ts (optional info/acceptInvite); docs/SPEC.md R-3.8.22, R-3.6.174)
  The desktop page's CSP only lets it reach the shell, and app/src-tauri isn't in this task's paths.
  - [x] Not yet: the desktop takes an invite link's server in the address field, and the invite is accepted in the web app; discovery waits for a shell command _(recommended, built)_
  - [ ] Add shell commands in app/src-tauri (outside this task's paths) for GET /info, /.well-known/allmend and POST /invites/accept
  - [ ] Other:

- [ ] **A78. An invited person with no account on an invite-only server can't join: the Join dialog says to sign in, and the sign-in now hides Create account** — built (app/src/shell/settings/Accounts.tsx:601)
  Review (behaviour): A self-hosted server is in its default mode: first-user, then `invite` after the first account (R-3.8.2, R-3.8.20). The operator invites a colleague by email, and the colleague opens the link in the web app. JoinDialog shows `accounts.join.signInFirst` ("Sign in with the email address the invite is for"). Its Sign in opens SignInDialog, which reads GET /info and, because `takesAccounts(info)` is false, leaves out Create account (`noAccounts`). The colleague has no account and nothing lets them make one: no signup path takes an invite token (crates/allmend-server/src/http/accounts.rs signup checks only SignupMode), and the spec has no operator command that creates an account. The proposal's 'members join by invite' (app-sync §3.16) therefore works only for people who already have an account, which on a closed server is nobody but the operator. Neither the spec nor the decisions say how an invited newcomer gets an account.
  - [x] (a): an invite token is the newcomer's permission to create an account with the invited address. Show Create account in the sign-in reached from the Join dialog and pass the token to signup. Record it in R-3.6.174 and R-3.8.2 as assumed. _(recommended, built)_
  - [ ] (a) An invite lets its invited email create an account even when sign-up is closed: the server's signup takes the invite token, and the Join dialog's sign-in offers Create account for that invite
  - [ ] (b) The operator creates accounts (a CLI command or the planned Server page), and the Join dialog tells a newcomer to ask the operator for one
  - [ ] (c) Current behaviour: no path; the operator has to open sign-up
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/settings/Accounts.tsx", "lens": "behaviour", "title": "An invited person with no account on an invite-only server can't join: the Join dialog says to sign in, and the sign-in now hides Create account", "unit": "app-ui"} -->

- [ ] **A79. After signing in on the desktop with a pasted invite link, the token is dropped without a word, so the user thinks they joined** — built (app/src/shell/settings/Accounts.tsx:316)
  Review (behaviour): On the desktop the user pastes an invite link into the address field, as the new hint suggests ("You can also paste an invite link here."). `serverAddress` keeps only the server, sign-in succeeds and the dialog closes. Per R-3.6.174 the desktop doesn't accept invites, but nothing tells the user that. Open from server… then doesn't list the shared vault, and nothing says the invite still has to be opened in a browser. The spec says the field takes an invite link and signs in to its server, but not what the user is told about the invite itself.
  - [x] (b): when parseInviteLink matched the address, show a short note after sign-in that the vault is joined by opening the invite link in a browser. Mark it assumed in R-3.6.173. _(recommended, built)_
  - [ ] (a) Current behaviour: sign in to the link's server and say nothing about the invite
  - [ ] (b) When the address was an invite link, say after signing in that joining the vault happens by opening the link in a browser (a new message in all locales)
  - [ ] (c) Offer to open the invite link in the browser after signing in
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/settings/Accounts.tsx", "lens": "behaviour", "title": "After signing in on the desktop with a pasted invite link, the token is dropped without a word, so the user thinks they joined", "unit": "app-ui"} -->
  Note (task app-sync/20, 2026-12-22): the desktop app now joins the invite itself after that sign-in (Join a shared vault, R-3.6.174); the browser note is left only for a platform that can't accept an invite.

- [ ] **A80. Who is the server's operator?** — built (task app-sync/12 · crates/allmend-server/src/db/operator.rs; docs/SPEC.md R-3.8.23)
  §Q20 (a) asks for an operator Server page but doesn't say how the operator is known.
  - [x] The first account (oldest by created_at, then id); no stored role _(recommended, built)_
  - [ ] An operator role in the account database
  - [ ] An [operator] email in the config file
  - [ ] Other:

- [ ] **A81. What can the operator do on the Server page?** — built (task app-sync/12 · app/src/shell/settings/ServerPanel.tsx; docs/SPEC.md R-3.8.23)
  §3.16 names the page but not its actions. The read-only page is the conservative choice.
  - [x] Only list accounts (vaults owned, devices, last use); sign-up mode stays in the config file, no removing or disabling accounts, no storage use shown _(recommended, built)_
  - [ ] Also change the sign-up mode and remove or disable accounts from the app
  - [ ] Other:

- [ ] **A82. Who may export a vault with its history?** — built (task app-sync/12 · crates/allmend-server/src/http/moving.rs export; docs/SPEC.md R-3.8.24)
  The spec doesn't restrict export. Agent tokens are refused for both export and import.
  - [x] Any member who can read it (an export holds nothing a pull doesn't) _(recommended, built)_
  - [ ] Owners only
  - [ ] Other:

- [ ] **A83. How are imported changes attributed when they name another person or device of the importing server?** — built (task app-sync/12 · crates/allmend-server/src/moving.rs Identities; docs/SPEC.md R-3.8.24)
  An archive is the importer's claim. Keeping ids as they were could name someone on this server as the author of text they never wrote.
  - [x] Recorded as moved-<id>; the importer's own ids and ids this server doesn't know are kept; agents keep their names _(recommended, built)_
  - [ ] Kept as they were
  - [ ] Mapped by email address
  - [ ] Every change recorded as the importer
  - [ ] Other:

- [ ] **A84. What happens when the archive lacks old versions that clean-up (GC) removed on the source server?** — built (task app-sync/12 · crates/allmend-server/src/moving.rs plan; docs/SPEC.md R-3.8.24)
  GC deletes old versions after the 30-day retention, so refusing would block moving almost every older vault.
  - [x] The history before them becomes opening revisions by the importer; the import is refused only when a file's current content is missing _(recommended, built)_
  - [ ] Refuse any archive that is missing any version
  - [ ] Other:

- [ ] **A85. Where is the Server page available?** — built (task app-sync/12 · app/src/platform/accounts.ts (optional serverPage/exportVault/importVault); docs/SPEC.md R-3.6.175)
  The desktop app's network calls run in its shell, which this task does not own.
  - [x] Only in the web app for now; the desktop app needs shell commands in app/src-tauri, which is outside this task _(recommended, built)_
  - [ ] In both the desktop and web apps
  - [ ] Other:
  Note (task app-sync/20, 2026-12-22): built for the desktop app too, as that task's brief asks (its shell's commands; R-3.6.175).

- [ ] **A86. Is an imported vault opened straight away?** — built (task app-sync/12 · app/src/shell/settings/ServerPanel.tsx; docs/SPEC.md R-3.6.175)
  This follows how R-3.6.174 handles joining a vault by invite.
  - [x] No: the page says to open it from Open from server… under Vaults _(recommended, built)_
  - [ ] Yes, it opens at once
  - [ ] Other:

- [ ] **A87. Does the smoke run move the vault between two servers?** — built (task app-sync/12 · deploy/smoke.sh)
  Moving between two real servers, with the moved-id rule, is tested in vault_move.rs.
  - [x] No: one server, export then import as a new vault, comparing the history and files byte for byte _(recommended, built)_
  - [ ] Start a second server in the smoke run
  - [ ] Other:

- [ ] **A88. server.error.incomplete takes a pre-joined file list with no count, so fi reads plural for one file and every locale gets an English ", " list** — built (app/src/i18n/locales/en-US.json:1847)
  Review (localisation): How many of the missing files a refused import names before it counts the rest.
  - [x] The first five named, the rest counted ('a, b, c, d, e and 35 others'), in the locale's list form _(recommended, built)_
  - [ ] Every file, with no limit
  - [ ] The first ten
  - [ ] Other:
  <!-- review: {"file": "app/src/i18n/locales/en-US.json", "lens": "localisation", "title": "server.error.incomplete takes a pre-joined file list with no count, so fi reads plural for one file and every locale gets an English \", \" list", "unit": "app-ui-core"} -->

- [ ] **A89. An import keeps every change line in memory with no overall bound, so one signed-in account can exhaust the server's memory** — built (crates/allmend-server/src/http/mod.rs:387)
  Review (security): The route takes `/vaults/import` with no body limit (R-3.8.24 says "no size limit but a line's"). crate::moving::read pushes each `change` line into `reader.changes` (a Vec<Change>) until the body ends, and each line may be up to max_line_bytes(max_blob_bytes), about 43 MB for the 32 MiB default. Nothing caps how many changes there are: `header.head` is the client's own number and is only compared after the whole body is read. Nothing caps how many imports run at once either. Any account, which on a SaaS server with open sign-up means anyone, can stream a header with a huge `head` followed by millions of change lines carrying large `ops`, or start a few of these at once, and the process runs out of memory. That takes every tenant down with it. A push is bounded (1 to 1000 ops, PUSH_BODY_LIMIT). The import has no equivalent bound.
  - [x] Keep the import's memory bounded. Either spill the parsed changes to a temporary file and stream them back for planning and commit, or add an operator setting that caps the bytes or changes one import may hold (and refuse with 413 or 422 past it), and limit how many imports run at once. Refuse a change line as soon as the count goes past `header.head`. Write the cap into R-3.8.24 alongside "no size limit but a line's". _(recommended, built)_
  - [ ] something else (say what under Other)
  - [ ] Other:
  <!-- review: {"file": "crates/allmend-server/src/http/mod.rs", "lens": "security", "title": "An import keeps every change line in memory with no overall bound, so one signed-in account can exhaust the server's memory", "unit": "vaultd-http"} -->

- [ ] **A90. An import cancelled mid-request (client disconnect, proxy timeout, shutdown) leaves its store vault behind with no account record** — built (crates/allmend-server/src/http/moving.rs:105)
  Review (behaviour): crate::moving::import creates the store vault first and purges it only when `fill(...).await` returns Err. The handler awaits this inside the HTTP request future. When the client disconnects after the body is sent, or a reverse proxy times out, hyper drops that future and the purge never runs. This is likely for a large vault, because the commit loop does one conditional store write per revision. The same happens on shutdown. The result is a store vault full of blobs and log objects with no account record. This is the orphan R-3.9.1 and the earlier fixed finding (vaults.rs:113) say must not exist, and GC never removes it. For a normal vault creation the window is one write. For an import it lasts the whole upload plus thousands of commits.
  - [x] Run the import in a task detached from the request (tokio::spawn and await its JoinHandle), so a dropped request cannot cancel it before its own cleanup. Alternatively, guard the store vault with a drop guard that spawns the purge. Add a test that drops the request mid-import and asserts `store_vault_ids()` is unchanged. _(recommended, built)_
  - [ ] something else (say what under Other)
  - [ ] Other:
  <!-- review: {"file": "crates/allmend-server/src/http/moving.rs", "lens": "behaviour", "title": "An import cancelled mid-request (client disconnect, proxy timeout, shutdown) leaves its store vault behind with no account record", "unit": "vaultd-http"} -->

- [ ] **A91. An import stopped part-way (process stop, restart or dropped request) leaves a store vault with every uploaded blob, and GC never removes it** — built (crates/allmend-server/src/moving.rs:671)
  Review (behaviour): How long an import may go without progress before GC takes it as stopped and purges its store vault. This also covers vaultd-http#2.
  - [x] An hour without a touch (the import touches its row at most once a minute while it makes progress) _(recommended, built)_
  - [ ] A shorter deadline (for example 10 minutes)
  - [ ] A day
  - [ ] Other:
  <!-- review: {"file": "crates/allmend-server/src/moving.rs", "lens": "behaviour", "title": "An import stopped part-way (process stop, restart or dropped request) leaves a store vault with every uploaded blob, and GC never removes it", "unit": "vaultd"} -->

- [ ] **A92. Any signed-in person can exhaust server memory: an import holds every change of an unbounded body in memory** — built (crates/allmend-server/src/moving.rs:834)
  Review (security): R-3.8.24 said only 'no size limit but a line's'. Bounding the memory an import holds needs a limit, a default and a number of imports per process that nothing written settles (the same question covers vaultd-http#1).
  - [x] [sync] max_import_history_bytes = 128 MiB of change lines (413 payload_too_large beyond), a change past the header's head or with more than 1000 ops refused at its line, and 2 imports per process (the rest wait) _(recommended, built)_
  - [ ] Spill the parsed changes to a temporary file, with no limit on memory
  - [ ] A larger default (for example 1 GiB), or a limit on the number of changes instead of bytes
  - [ ] Other:
  <!-- review: {"file": "crates/allmend-server/src/moving.rs", "lens": "security", "title": "Any signed-in person can exhaust server memory: an import holds every change of an unbounded body in memory", "unit": "vaultd"} -->

- [ ] **A93. How often does a sync round refresh the device's members cache, and what does Settings' "Members as of {time}" mean?** — built (task app-sync/18 · crates/vault-core/src/sync/client.rs (MEMBERS_REFRESH, learn_members); docs/SPEC.md R-3.1.82; app/src/shell/people/PeopleSection.tsx shows it)
  R-3.1.82 says the cache is "replaced in full from the server by app sync" with an optional `as_of`, but gives no interval and doesn't say whether `as_of` means last confirmed or last changed.
  - [x] Fetch the list when the cache is a minute old or more (or missing, unreadable or dated in the future), and write `as_of` on every fetch, so the time is when the server last confirmed the list _(recommended, built)_
  - [ ] Fetch the list every round
  - [ ] Write the cache only when the list changed, so `as_of` is when the list last changed
  - [ ] Other:

- [ ] **A94. How quickly does the app ask the server for names again after changes come into a vault?** — built (task app-sync/18 · app/src/shell/syncPeople.tsx (ASK_GAP_MS); docs/SPEC.md R-3.6.23)
  The brief asks for a throttle so a busy vault doesn't ask every round. The spec sets no number, and journey 1 expects the name within 15 s of the change arriving.
  - [x] At once if the vault was last asked 10 s ago or more, else once at the end of those 10 s (at most six asks a minute per vault) _(recommended, built)_
  - [ ] Only when a shown name is an unknown `user:` id
  - [ ] A longer gap, such as 30 s, asking only at the end of the gap
  - [ ] Other:

- [ ] **A95. Where should the coverage run build its instrumented test programs?** — built (task app-sync/19 · scripts/coverage.sh (before `eval "$(cargo llvm-cov show-env --sh)"`), pinned by scripts/coverage.test.sh; decision docs/decisions/2026-12-22-the-coverage-run-builds-into-its-own-target-folder.md)
  The cost is one more debug build of the workspace on disk, and the first coverage run after this change builds from cold. Keeping target/debug would still leave coverage exposed to builds made outside the gate.
  - [x] Its own folder, target/coverage (set and exported in scripts/coverage.sh before cargo llvm-cov show-env) _(recommended, built)_
  - [ ] Keep target/debug and run the gate's checks or the coverage programs one at a time
  - [ ] Other:

- [ ] **A96. How should the next unexplained allmend-server start failure be recorded?** — built (task app-sync/19 · crates/test-support/src/server.rs (Server::keep_failure, failures_dir))
  The syncclient failure could not be reproduced. The brief asks for the next one to name itself even when the test output is not kept. The report gives the test name, the test program, whether the binary was replaced since it was built, the config, stdout and the log.
  - [x] A report file per failure in target/allmend-server-failures/, named in the panic _(recommended, built)_
  - [ ] Only the panic message, as before
  - [ ] Other:

- [ ] **A97. When does the desktop sign-in look up the server for an email address or a domain?** — built (task app-sync/20 · app/src/shell/settings/Accounts.tsx (SignInDialog target/attempt); docs/SPEC.md R-3.6.173 (marked assumed))
  The password goes to whatever server the domain names over https. The field shows that server afterwards, so a retry asks the server and not the domain again.
  - [x] When Sign in or Create account is pressed; the field then shows the server's address and the sign-in goes on in one step _(recommended, built)_
  - [ ] As the user types or leaves the field, showing the server before anything is sent
  - [ ] Only on a separate 'Find server' button
  - [ ] Other:

- [ ] **A98. What does the address field's hint say now that it also takes an email or a domain?** — built (task app-sync/20 · app/src/i18n/locales/*.json accounts.serverHint (outside this task's paths); docs/SPEC.md R-3.6.173 (marked assumed))
  The catalogues aren't in this task's owned paths, so no copy could change. The hint claims less than is built, never more.
  - [ ] Unchanged ('You can also paste an invite link here.'): the lookup works but the hint doesn't mention it _(recommended, built by task app-sync/20)_
  - [x] New hint text in all twelve catalogues naming email and domain too _(built by task app-sync/25, whose brief asks for it: 'You can also enter an email address or a domain to find its server, or paste an invite link here.')_
  - [ ] Other:

- [ ] **A99. After signing in on the desktop with a pasted invite link, is the invite accepted at once?** — built (task app-sync/20 · app/src/shell/settings/Accounts.tsx (Accounts: pasted invite, JoinDialog); docs/SPEC.md R-3.6.174)
  This reuses the web's dialog and its outcomes: wrong account with Sign out, expired, already a member, member quota. Close forgets the invite.
  - [x] The Join a shared vault dialog opens and the user presses Join vault, as on the web _(recommended, built)_
  - [ ] Accept the invite automatically right after the sign-in
  - [ ] Other:

- [ ] **A100. How does the desktop app say that no server was found for a domain?** — built (task app-sync/20 · app/src-tauri/src/accounts/server.rs (find); docs/SPEC.md R-3.6.173, R-3.8.22)
  A new message would need catalogue changes outside this task's paths. A domain's self-signed certificate is never offered for acceptance; only a server's is (R-3.4.33).
  - [x] Reuse invalidAddress ('That isn't a server address. Enter one like https://…'); an unreachable domain uses unavailable; a domain certificate the system refuses uses certificate, with nothing to accept _(recommended, built)_
  - [ ] Add a new code and message 'No Allmend server is published for this domain'
  - [ ] Other:

- [ ] **A101. Does a desktop export say anything once saved, or when the save dialog is cancelled?** — built (task app-sync/20 · app/src/shell/settings/ServerPanel.tsx (exportOne); docs/SPEC.md R-3.6.175)
  No catalogue text exists for 'saved', and the user picked the location themselves in the dialog.
  - [x] Nothing in either case, as with a browser download _(recommended, built)_
  - [ ] Show a 'Saved to …' status after saving
  - [ ] Other:

- [ ] **A102. How long may a desktop import take before it is given up?** — built (task app-sync/20 · crates/vault-core/src/sync/account/hosting.rs IMPORT_TIMEOUT; decision 2026-12-22-the-desktop-finds-a-server-through-its-shell-streams-history)
  reqwest's blocking timeout covers sending the body and waiting for the answer together, and the server answers only once the whole archive is stored. Recorded as a technical decision, not marked in the spec.
  - [x] One hour from the first byte sent to the server's answer (IMPORT_TIMEOUT); exports have no total limit, only a 30-second wait per read _(recommended, built)_
  - [ ] Use the account client's 30-second limit
  - [ ] No limit at all
  - [ ] Other:

- [ ] **A103. Does the self-hosted compose stack serve the web app at / by default?** — built (task app-sync/08 · deploy/compose.yml, deploy/allmend-server/Dockerfile; docs/assumptions/app-sync.md#a63)
  The proposal says the image ships the web build but not whether the default compose stack turns it on. Already recorded as an open assumption by the earlier build.
  - [x] Yes: deploy/compose.yml sets `[web] dir` to the image's web build _(recommended, built)_
  - [ ] No: serving the web app is opt-in configuration
  - [ ] Other:

- [ ] **A104. Should the server image ship a third-party notices file for the web app's npm packages (and the server's crates)?** — built (task app-sync/08 · deploy/allmend-server/Dockerfile; docs/assumptions/app-sync.md#a64)
  The desktop bundles carry a notices file (R-3.6.145), but nothing in the spec says the server image must. Already recorded as an open assumption.
  - [x] Not yet: the image ships the web build without a notices file _(recommended, built)_
  - [ ] Generate and ship THIRD-PARTY-NOTICES in the image, as the desktop bundles do
  - [ ] Other:

- [ ] **A105. When does the web app ask the browser to keep its storage (navigator.storage.persist())?** — built (task app-sync/10 · app/src/pwa/register.ts (keepForOffline); docs/SPEC.md R-3.12.15)
  §3.19 says the app asks, not when. Firefox shows a prompt, so asking on a first visit, before anything is stored, may surprise.
  - [x] At every start, once the page has loaded, in a browser that keeps files, unless the storage is persistent already _(recommended, built)_
  - [ ] Only when a vault is first put in the browser's storage (Open from server, a new browser vault)
  - [ ] Only when the user asks, from a button in Settings
  - [ ] Other:

- [ ] **A106. Does the web app show an Install prompt of its own?** — built (task app-sync/10 · docs/spec/06-ux.md "Web specifics")
  06 said 'Prompt to install as a PWA', but step 18 doesn't name a prompt, and one would need 12 catalogues and an iOS-specific hint.
  - [x] No: people use the browser's own Install / Add to Home Screen, and the Tailscale guide says where to find it _(recommended, built)_
  - [ ] Yes: an Install button (Chromium's beforeinstallprompt) and a hint for iOS's Share → Add to Home Screen
  - [ ] Other:

- [ ] **A107. When does a new version of the web app take over?** — built (task app-sync/10 · app/src/pwa/serviceWorker.ts (serve); docs/SPEC.md R-3.12.13)
  Taking over at once breaks an open page that still loads the old build's code chunks. Waiting means a home-screen app updates only after it has been closed once.
  - [x] Once no page of the app is open (no skipWaiting); an open page keeps the code it started with _(recommended, built)_
  - [ ] At once (skipWaiting), with a 'Reload for the new version' notice
  - [ ] Other:

- [ ] **A108. Which files does the service worker keep?** — built (task app-sync/10 · app/vite.config.ts (installableWeb); app/src/pwa/precache.ts)
  Keeping everything makes every feature work offline at the cost of a 20 MB first download. The other option leaves features never used online unavailable offline.
  - [x] Every file of the build except source maps (about 20 MB), downloaded once per version after the page has loaded _(recommended, built)_
  - [ ] Only what the app loads at start; the rest (diagrams, PDF, other languages) kept the first time it is used
  - [ ] Other:

- [ ] **A109. Where does Settings say that the app won't open offline (§3.11 'Settings says so')?** — built (task app-sync/10 · app/src/shell/settings/OfflineNote.tsx; app/src/shell/views/SettingsView.tsx; docs/SPEC.md R-3.12.16)
  §3.11 says Settings says so but not where. The note gives no cause beyond 'only a server with a trusted HTTPS certificate', because a failed registration doesn't tell the page why.
  - [x] Settings → Vaults, under Open from server…, shown only when the worker couldn't be registered _(recommended, built)_
  - [ ] Settings → Accounts, beside the web server's row
  - [ ] Not built in this step
  - [ ] Other:

- [ ] **A110. Where does the home-server-on-Tailscale guide live?** — built (task app-sync/10 · docs/guides/home-server-on-tailscale.md)
  The task names docs/guides/, while the proposal said deploy/, which is outside this task's paths. A link from deploy/README.md is a one-line follow-up.
  - [x] docs/guides/home-server-on-tailscale.md, which deploy/README.md doesn't link to yet _(recommended, built)_
  - [ ] deploy/, beside the compose file, as §3.20 says
  - [ ] Other:

- [ ] **A111. (verify on a phone) Does iOS Safari use the 180 px apple-touch-icon, open standalone from the home screen, and keep a home-screen app's storage past the 7-day rule?** — built (task app-sync/10 · app/index.html; docs/SPEC.md R-3.12.14; docs/guides/home-server-on-tailscale.md §4)
  §3.19 marks iOS Safari's limits '(verify)'. Playwright's WebKit is not iOS Safari, and there is no iPhone here.
  - [x] Assumed yes, built with apple-touch-icon, apple-mobile-web-app-capable, apple-mobile-web-app-title, status-bar-style 'default' and manifest display: standalone _(recommended, built)_
  - [ ] Needs changes found on a real iPhone (for example status-bar-style black-translucent, or a different icon size)
  - [ ] Other:

- [ ] **A112. (verify per browser) Do browsers refuse a service worker on a page whose certificate they don't trust?** — built (task app-sync/10 · docs/SPEC.md R-3.12.13, R-3.12.16; app/src/i18n/locales/*.json settings.offlineUnavailable)
  §3.11 says '(verify per browser before the step)'. Here it was only exercised in Playwright with ignoreHTTPSErrors, which is not a person accepting a certificate warning, and not in Firefox or Safari.
  - [x] Assumed yes in every browser, so the Settings note and the guide steer people to a trusted certificate _(recommended, built)_
  - [ ] Some browsers register one after the user accepts the certificate
  - [ ] Other:

- [ ] **A113. (verify against Tailscale's documentation) Is 'sudo tailscale serve --bg 8080' (with MagicDNS and HTTPS Certificates on) the way to get the publicly trusted *.ts.net certificate, kept across restarts, and does serve set X-Forwarded-For?** — built (task app-sync/10 · docs/guides/home-server-on-tailscale.md §2)
  §3.20 marks Tailscale's certificate '(verify ...)'. Nothing here could reach Tailscale to check it.
  - [x] Assumed as the guide says; it tells people to leave trust_forwarded_for off unless they know serve sets the header _(recommended, built)_
  - [ ] The commands or flags differ on the owner's Tailscale version, or serve sets the header and the guide should switch trust_forwarded_for on
  - [ ] Other:

- [ ] **A114. Which colours does the manifest and the page's theme-color use?** — built (task app-sync/10 · app/public/manifest.webmanifest; app/index.html)
  A manifest is static, and following the chosen scheme would need a script to update theme-color.
  - [x] The default scheme's (Meadow) background: light #f8faf9, dark #131c18 by system mode _(recommended, built)_
  - [ ] Follow the scheme chosen in Settings at run time
  - [ ] Other:

- [ ] **A116. How should a session's writes be attributed (§Q16 (a): co-authors, and undo of the session as a whole in Changes)?** — built (task app-sync/15 · docs/SPEC.md R-3.6.177)
  A push carries one actor and history has no co-author field. Adding one changes the history format, the wasm and the desktop shell, which are outside this task's paths. Per-user Ctrl+Z inside the session is built.
  - [x] The writer is recorded alone (as §Q16 (b)) until history has a co-author field _(recommended, built)_
  - [ ] Add a co-authors field to the push and history, and a session-level undo in the Changes feed
  - [ ] Other:

- [ ] **A117. Is sharing one's presence on or off by default?** — built (task app-sync/15 · docs/SPEC.md R-3.6.178; app/src/core/live.ts sharePresence; app/src/shell/settings/LiveSharing.tsx)
  §Q15 (a) says a person can turn it off, which implies on by default, but doesn't say so.
  - [x] On by default, kept per browser, switched in Settings → Accounts _(recommended, built)_
  - [ ] Off until the person turns it on
  - [ ] Other:

- [ ] **A118. What happens when the same note is open in two panes of one page, and which note is the page's presence?** — built (task app-sync/15 · docs/SPEC.md R-3.6.176; app/src/shell/editor/NoteEditor.tsx live effect)
  Panes of one page already share one document (R-3.6.109). A session per pane would relay messages to itself.
  - [x] One participant per page per vault: the active pane's note; two panes of the same note start no session (they already share one document) _(recommended, built)_
  - [ ] One participant per pane
  - [ ] Other:

- [ ] **A119. How often does the writer write the session's text?** — built (task app-sync/15 · docs/SPEC.md R-3.6.177; app/src/shell/editor/liveSession.ts LIVE_WRITE_MS)
  The proposal says 'every few seconds'.
  - [x] At most 2 s after a change, and when the session ends _(recommended, built)_
  - [ ] Every 5 s
  - [ ] Only at the normal save delay
  - [ ] Other:

- [ ] **A120. Where does a line added from outside go when the session typed at the same spot?** — built (task app-sync/15 · app/src/shell/editor/liveText.ts bridge; docs/SPEC.md R-3.6.177)
  Found by the e2e: an agent's task ran on after the words being typed. Nothing is lost either way, but only 'before' keeps the lines whole.
  - [x] Before the session's typing, so lines from outside stay whole _(recommended, built)_
  - [ ] After the session's typing
  - [ ] Other:

- [ ] **A121. During a session the line under the title leaves out viewers who also have the note open** — built (app/src/shell/editor/LiveHere.tsx:42)
  Review (behaviour): With state 'off' the line names everyone with the note open, viewers included. Once a session runs it names only `state.with`, the editors in the session. R-3.6.178 says the line 'names the others with it open' and gives 'Editing live with ana' for a session, but doesn't say whether a viewer with the note open is still named. As built, a viewer drops off the line as soon as a session starts, so the editors don't know someone is watching.
  - [x] 'Editing live with ana; bo also has it open': participants, then viewers _(recommended, built)_
  - [ ] Name only the session's participants (current)
  - [ ] Name everyone in the live sentence
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/editor/LiveHere.tsx", "lens": "behaviour", "title": "During a session the line under the title leaves out viewers who also have the note open", "unit": "app-ui-editor"} -->

- [ ] **A122. A live stream that falls behind loses relay messages and presence changes and says only `resync`, which the live client ignores** — built (crates/allmend-server/src/http/sync.rs:390)
  Review (behaviour): Relay and presence announcements now share each vault's broadcast channel (capacity 64) with revisions. Typing in a session produces bursts of relays. A live stream whose reader is slower, such as a phone on a poor link, gets `RecvError::Lagged`, and `event_stream` answers only `resync`. `app/src/core/live.ts` handles only `presence` and `relay`, so the session silently misses updates. R-3.9.16 promises relays 'in the order sent'. The participant also keeps showing stale presence until the next change. The same bursts push plain (non-live) streams into `resync` and full pulls as well. The spec does not say what a live participant should get after missing messages.
  - [x] Send a fresh `presence` after `resync` on a live stream, and state in R-3.9.16 that a `resync` on a live stream means relays may have been lost, so the client restarts its session sync. Move live announcements to their own channel so plain streams no longer lag because of typing bursts. _(recommended, built)_
  - [ ] Current: send only `resync`, so missed relays and presence are lost silently
  - [ ] After `resync`, a live stream also sends a fresh `presence`, the spec says relays can be lost on lag, and the client restarts its session sync on `resync`
  - [ ] End a live stream that lags, so the client reconnects and rejoins the session (its presence ends and the session re-seeds per R-3.6.177)
  - [ ] Give live announcements a channel of their own per vault, so they never push plain streams into `resync`
  - [ ] Other:
  <!-- review: {"file": "crates/allmend-server/src/http/sync.rs", "lens": "behaviour", "title": "A live stream that falls behind loses relay messages and presence changes and says only `resync`, which the live client ignores", "unit": "vaultd-http"} -->

- [ ] **A123. Should the app-sync proposal's status be set to `built` now?** — built (task app-sync/16 · docs/proposals/app-sync.md frontmatter `status:` and the opening paragraph of "Built")
  Task 17 is still `ready`. discipline takes tasks only from proposals that are `accepted` or `building` (tasks.py APPROVED), so marking the proposal built would stop task 17 from being built, and the status would claim more than the code holds.
  - [x] Keep `building` until task app-sync/17 (per-agent tokens from Connect) is done, and say why in "Built" _(recommended, built)_
  - [ ] Set it to `built` now, as the brief asks
  - [ ] Other:

- [ ] **A124. Which answer to §Q14 do the spec and decisions cite?** — built (task app-sync/16 · docs/SPEC.md R-3.6.176; docs/decisions/2026-12-22-live-co-editing-uses-yjs-and-y-codemirror-next-opt-in-live-e.md)
  The proposal's answers section says §Q14–§Q21 each took (a), and task 15's brief says §Q14 (a). Only the spec line and the decision said (b).
  - [x] (a): the owner's answer of 2026-12-01 ("I agree to all"), built as its own step after the others; R-3.6.176 and the 2026-12-22 live co-editing decision corrected to say so _(recommended, built)_
  - [ ] Leave the earlier citation of (b)
  - [ ] Other:

- [ ] **A125. Where do the "(verify)" points that could not be checked here go?** — built (task app-sync/16 · docs/assumptions/app-sync.md; docs/proposals/app-sync.md "Built")
  The brief says to use `discipline assumptions add`, but builders must not run state-changing assumptions commands. Every unverified point the built code depends on already has an open item.
  - [x] Leave them as the existing open assumptions A111 (iOS Safari), A112 (service worker behind an untrusted certificate) and A113 (tailscale serve), and list them in the proposal's "Built"; add no new item, because a builder may not run `discipline assumptions add` _(recommended, built)_
  - [ ] Add new items with `discipline assumptions add`, as the brief says
  - [ ] Other:

- [ ] **A126. Who runs the real-phone check, and what does it cover?** — built (task app-sync/16 · docs/decisions/2026-12-23-app-sync-s-last-conventions-a-device-token-reaches-the-whole.md)
  Proposal §3.19 names this check as a convention but does not say what it covers. Playwright's WebKit is not iOS Safari.
  - [x] The release's owner runs it before any release that changes the phone layout: the web app opened from the home screen on an iPhone and an Android phone, the bottom bar, a swipe each way, capture and one sync round, with the result in the release notes _(recommended, built)_
  - [ ] No real-phone check; rely on the phone journeys in Playwright
  - [ ] Other:

- [ ] **A127. What happens when the server refuses a local agent's own token (revoked, ended, or its role may not write)?** — built (task app-sync/17 · crates/vault-core/src/sync/account/agents.rs (AgentTokens::push_as); docs/SPEC.md R-3.4.36)
  The brief asked for the most cautious option. Holding back only that agent's operations would mean changing the sync client (crates/vault-core/src/sync/client.rs), which this task does not own, so the whole round stops instead.
  - [ ] That agent's push is refused and never sent with the device's token. The round stops there, so the agent's changes and anything the round had not yet pushed wait. The kept token is marked refused, and later rounds refuse at once until the agent is connected again in Connect or 'Stop using' is chosen. Reported as `agentSignIn` in the app; `allmend sync` exits 1 naming the agent and Settings → Agents; an MCP claim fails with the server's refusal _(recommended, built by task app-sync/17)_
  - [ ] Retry the push with the device's token, so the device vouches for the agent
  - [x] Hold only that agent's operations and push everyone else's, never as the device's; the round then fails with the agent's refusal (`agentSignIn` in the app, `allmend sync` exit 1), and an MCP claim is refused as `agent_sign_in`, saying to renew the agent's sign-in in Connect _(built by task app-sync/24 · crates/vault-core/src/sync/client.rs (round); crates/vault-mcp/src/service.rs (unconfirmed); docs/decisions/2026-12-23-a-refused-agent-token-holds-back-only-that-agent-s-changes-i.md)_
  - [ ] Other:

- [ ] **A128. When Revoke is pressed in Settings → Agents on a token this computer keeps, should the computer keep the token or forget it?** — built (task app-sync/17 · crates/vault-core/src/sync/account/agent_api.rs (revoke_agent_token); app/src/shell/settings/ServerTokens.tsx; docs/SPEC.md R-3.4.36)
  Forgetting it silently would turn a revoked agent back into one the device vouches for, which hides who wrote the changes.
  - [x] Keep it, marked refused, so the agent's changes wait. 'Stop using' revokes the token and forgets it, after which the device vouches for the agent again _(recommended, built)_
  - [ ] Forget it, so the device vouches for the agent again right away
  - [ ] Other:

- [ ] **A129. An agent already has a token on a server and is connected for a second vault on that server, or with different access. What happens to its token?** — built (task app-sync/17 · crates/vault-core/src/sync/account/agent_api.rs (issue_agent_token); docs/SPEC.md R-3.4.36)
  R-3.8.7 makes token names unique among one account's active tokens, and the token's name is the agent's name as the server records it.
  - [x] One token per agent per server: the old token is revoked and a new one is created covering both vaults, with the access chosen last _(recommended, built)_
  - [ ] One token per agent per vault, under generated names
  - [ ] Other:

- [ ] **A130. Does signing out of a server also forget the agent tokens this computer keeps for it?** — built (task app-sync/17 · docs/SPEC.md R-3.4.36)
  The spec says nothing about this. Sign-out is left unchanged.
  - [x] No: the kept agent tokens stay; they are listed and can be stopped in Settings → Agents _(recommended, built)_
  - [ ] Yes: sign-out revokes and forgets them too
  - [ ] Other:

- [ ] **A131. What about an agent whose name cannot be a token name (more than 64 characters, or characters other than A-Z a-z 0-9 . - _)?** — built (task app-sync/17 · crates/vault-core/src/sync/account/agents.rs (agent_token_name_ok); app/src/shell/views/ConnectDialog.tsx (tokenNameOk))
  Agent names (R-3.3.8) allow more characters than token names (R-3.8.7).
  - [x] It gets no token and the device keeps vouching for it. In Connect the checkbox is disabled and says why _(recommended, built)_
  - [ ] Make up a different token name for it
  - [ ] Other:

- [ ] **A132. Where is renewing a refused agent token done?** — built (task app-sync/17 · app/src/shell/settings/ServerTokens.tsx; the agentSignIn messages in the 12 catalogues)
  The brief says the user is told to renew the agent's sign-in in Connect.
  - [x] By connecting the agent again in Connect with 'its own sign-in' ticked. Settings → Agents offers Revoke and Stop using _(recommended, built)_
  - [ ] A separate Renew button in Settings → Agents
  - [ ] Other:

- [ ] **A133. An agent token issued in Connect stays kept and in use after the user unticks the option or cancels the dialog** — built (app/src/shell/views/ConnectDialog.tsx:549)
  Review (behaviour): ownSignIn issues the token when the details step is submitted, before anything is planned, as R-3.6.78 says. The token is kept on this computer, and R-3.4.36 says every later sync pushes that agent's work with it. Now suppose the user ticks "Give agent:cursor its own sign-in", presses Review, then presses Back and unticks the box, or cancels the dialog at the review step. The token is still kept and still used for the agent's pushes, but the dialog's last visible state said "off" (or nothing was connected at all). Nothing in the dialog calls forgetAgentToken. The spec says when the token is asked for, but not what unticking or cancelling afterwards should do.
  - [x] Option 2: a token this dialog issued is forgotten (forgetAgentToken) when the user unticks the box and submits again, or closes the dialog before connecting. The visible state then matches what the sync uses. Record the answer in R-3.4.36 and R-3.6.78. _(recommended, built)_
  - [ ] Keep it as now: the token stays kept once issued, and the user removes it from Settings → Agents → Server tokens
  - [ ] Unticking after a token was issued in this dialog calls forgetAgentToken on the next submit, and so does closing the dialog before Connect completes
  - [ ] Ask for the token only when the change is actually connected (after the review step), not before planning
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/views/ConnectDialog.tsx", "lens": "behaviour", "title": "An agent token issued in Connect stays kept and in use after the user unticks the option or cancels the dialog", "unit": "app-ui-tasks"} -->

- [ ] **A134. Should Connect by URL also issue an agent token and show it once to copy, for hosted agents that cannot sign in through OAuth?** — built (task app-sync/21 · app/src/shell/views/ConnectDialog.tsx (CloudConnect); docs/SPEC.md R-3.6.78)
  The proposal (§3.13a) says the address plus the OAuth flow; the brief adds a token shown once. That needs a new platform call and Tauri command that return a secret, in app/src/platform and app/src-tauri, which this task doesn't own. The proposal also puts a token 'Create' button in Settings → Agents later.
  - [x] No: the address only; the agent's token comes from the server's OAuth consent (R-3.11.4, R-3.11.6), named after the agent and listed under Server tokens (built) _(recommended, built)_
  - [ ] Yes: Connect issues a role-scoped token (viewer or editor, for the chosen vault) and shows its secret once to copy, beside the address
  - [ ] Other:

- [ ] **A135. When is 'An agent in the cloud' offered, and how many addresses does it show?** — built (task app-sync/21 · app/src/shell/views/ConnectDialog.tsx (cloudServers, the agent step))
  The vault is chosen after the agent in the dialog, and the OAuth consent picks the vaults on the server (R-3.11.4).
  - [x] Once any open folder vault syncs: one choice after 'Another agent', listing one address per server, since the consent page picks the vaults (built) _(recommended, built)_
  - [ ] Only when the selected vault syncs, with that vault's server alone
  - [ ] Other:

- [ ] **A136. Which address is shown: the server's public URL or the address this computer syncs with?** — built (task app-sync/21 · app/src/shell/views/ConnectDialog.tsx (mcpAddress); decision 2026-12-23-connect-by-url-gives-the-server-s-public-mcp-address-from-ge)
  R-3.11.5 requires the OAuth resource to be <public_url>/mcp; behind a proxy the app's address can differ.
  - [x] GET /info's public URL + /mcp, falling back to the sync address when the server doesn't answer (built) _(recommended, built)_
  - [ ] Always the sync address + /mcp
  - [ ] Other:

- [ ] **A138. When a round holds back a refused agent's changes and pushes the rest, should the round end as failed (with the agent's refusal) or as synced with the held agent reported?** — built (task app-sync/24 · crates/vault-core/src/sync/client.rs (SyncClient::round); docs/SPEC.md R-3.4.36)
  The brief says the held changes wait "marked as the agent's sign-in needing renewal". The app shell, which isn't in this task's paths, reads that only from the round's error. A synced status would also hide that the agent's work is waiting.
  - [x] The round fails with the agent's refusal after pushing everything else, so the app shows agentSignIn and allmend sync exits 1, as before _(recommended, built)_
  - [ ] The round succeeds and the report lists the held agents; the app and CLI show it as a warning
  - [ ] Other:

- [ ] **A139. What should the MCP call a claim refused because the agent's own sign-in was refused, and how should it word it?** — built (task app-sync/24 · crates/vault-mcp/src/service.rs (unconfirmed, AGENT_SIGN_IN); crates/vault-cli/src/commands.rs; docs/SPEC.md R-3.3.40, R-3.4.30, R-3.4.36)
  Agents decide what to do from the code, and renewing a sign-in needs a person, not a retry. Both causes reach the MCP as the same transport error, so telling them apart would mean widening that error.
  - [x] A new code `agent_sign_in` with one message covering both causes (the server refused the sign-in, or the keychain couldn't be read): renew it in the app's Connect, or unlock the keychain. The CLI exits 1 _(recommended, built)_
  - [ ] Keep `sync_error`, with only the message reworded
  - [ ] Separate codes for the server's refusal and for an unreadable keychain
  - [ ] Other:

- [ ] **A140. While an agent's changes are held back, every round throws away its report, so too-large files, skipped files and merged conflicts are never reported** — built (crates/vault-core/src/sync/client.rs:675)
  Review (behaviour): The spec and decision 2026-12-23 do not say how to report the files a round left out (too large or skipped) and its merges when the round fails only because a local agent is held back. The fix leaves the error, the status and the exit code unchanged. The partial report can be read from SyncClient::held_report() (crates/vault-core/src/sync/client.rs). The app shows its skipped and too_large files as it does for a synced round (app/src-tauri/src/sync/mod.rs). Before the error, `allmend sync` and `allmend watch` print the round under the headline "Synced all but the waiting agents' changes at rev N: ...", followed by the usual "Not synced: ..." lines (in JSON mode, the report as JSON on stdout). This is in SPEC R-3.4.36, marked (assumed 2026-12-23, not confirmed).
  - [x] Keep the error, keep the round's partial report on the client (held_report), and have the app and the CLI show its files left out and its counts before the error _(recommended, built)_
  - [ ] A new SyncError::AgentHeld { refusal, report } variant that carries the report in the error
  - [ ] Do not report files left out while an agent is held back (what happened before this fix)
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/client.rs", "lens": "behaviour", "title": "While an agent's changes are held back, every round throws away its report, so too-large files, skipped files and merged conflicts are never reported", "unit": "vault-core-sync"} -->

- [ ] **A141. When `allmend login` is given an email address and no `--email` or `ALLMEND_EMAIL`, is that address the account's email?** — built (task app-sync/25 · crates/vault-cli/src/find.rs (email_of), crates/vault-cli/src/remote.rs (login); docs/SPEC.md R-3.3.61 (marked assumed))
  The brief says login takes an email or a domain but not where the account's email then comes from.
  - [x] Yes: the email address given is the account's email; a bare domain still needs `--email` (exit 2) _(recommended, built)_
  - [ ] No: always require `--email` or `ALLMEND_EMAIL`
  - [ ] Other:

- [ ] **A142. What does `allmend login` do when a domain's /.well-known/allmend names a server over plain http on another computer?** — built (task app-sync/25 · crates/vault-cli/src/find.rs (reached_safely); docs/SPEC.md R-3.3.61 (marked assumed))
  R-3.8.22 says the found server is taken "as an address typed would be". The CLI accepts typed http, but here the user never typed it, and the password would cross the network in clear.
  - [x] Refuse it (exit 1) before any password is sent, as the desktop does (R-3.4.33); a server typed with http:// is still taken as before _(recommended, built)_
  - [ ] Take it like a typed http address (the CLI is laxer than the desktop)
  - [ ] Other:

- [ ] **A143. What does `allmend login` use GET /info for, and what does it show of the lookup?** — built (task app-sync/25 · crates/vault-cli/src/find.rs (password_server), crates/vault-cli/src/remote.rs (login); docs/SPEC.md R-3.3.61)
  The brief names /info as part of the lookup but not what the CLI does with it. The CLI has no Create account, so the only use left is the sign-in method and the server's name.
  - [x] Read /info before the password prompt: refuse a server whose sign_in lacks "password" (exit 1); go on when /info is missing or unreachable. Name the server found on stderr ('note: <given> names the server <url> (<name>)'). Stdout and JSON are unchanged _(recommended, built)_
  - [ ] Only look up via /.well-known, without /info
  - [ ] Print the server's name in stdout or JSON as well
  - [ ] Other:

- [ ] **A144. What is the new wording of accounts.serverHint?** — built (task app-sync/25 · app/src/i18n/locales/*.json accounts.serverHint; docs/assumptions/app-sync.md A98)
  The brief asks that the hint name the lookup. The exact copy is a wording choice. A98 has been updated to show the new hint as built.
  - [x] 'You can also enter an email address or a domain to find its server, or paste an invite link here.' (and per-market versions in the eleven other catalogues) _(recommended, built)_
  - [ ] Mention only the email address, not the domain
  - [ ] Other:

- [ ] **A145. While a refused agent's changes are held, another device edits the same file and the next pull merges the two under that device's name; the agent's text then goes out as the device's (R-3.9.14: a file someone else also changed is the device's). Should held agent text in a merged file wait too?** — built (task app-sync/24 · crates/vault-core/src/sync/client.rs (SyncClient::round); docs/SPEC.md R-3.9.14, R-3.4.36)
  Possible before task 24, but holding the agent back makes the window longer. Found by task 24's builder.
  - [x] Leave it as built until co-authored records (task app-sync/22) exist, then record the agent as a co-author of the merge _(recommended, built)_
  - [ ] Hold the whole merged file until the agent's sign-in is renewed
  - [ ] Other:

- [ ] **A146. Which co-authors does a session's write name: everyone since the session started, or only those who typed since the last write?** — built (task app-sync/22 · app/src/shell/editor/liveSession.ts (typists); docs/SPEC.md R-3.6.177 (marked assumed 2026-12-23))
  §Q16 (a) says the writes name everyone in the session but not over which span. The cumulative list makes the session's group name everyone even when compaction merges records.
  - [x] Everyone whose typing reached the page since the session started (cumulative) _(recommended, built)_
  - [ ] Only those who typed since the previous write
  - [ ] Other:

- [ ] **A147. Does Undo session run straight away, or open the bulk undo's dry-run dialog first?** — built (task app-sync/22 · app/src/shell/changes/ChangesView.tsx (SessionGroup); docs/SPEC.md R-3.6.177 (marked assumed 2026-12-23))
  The proposal says 'undo a session as a whole' without naming a flow. What was changed again since the session stays either way.
  - [x] Straight away, as a change's own Undo does, with a toast that says how many changes couldn't be undone _(recommended, built)_
  - [ ] First show the bulk undo dialog with its dry run
  - [ ] Other:

- [ ] **A148. Can any member of the vault be named as a co-author, or only members who may write?** — built (task app-sync/22 · crates/allmend-server/src/db/members.rs (all_members); crates/allmend-server/src/http/sync.rs; docs/SPEC.md R-3.9.14)
  A viewer can't type in a live session, so in practice only writers appear. Checking roles too would refuse a write whose co-author was demoted mid-session.
  - [x] Any member, in any role (a member of another vault never) _(recommended, built)_
  - [ ] Only editors and owners
  - [ ] Other:

- [ ] **A149. How does the Changes feed show a session's changes?** — built (task app-sync/22 · app/src/shell/changes/group.ts; docs/SPEC.md R-3.6.177; docs/spec/06-ux.md)
  Gathering the whole session is what makes 'undo the session as a whole' possible when an agent wrote in between. On the writer's own device, its own writes are named as its other edits are ('This app').
  - [x] One group per vault and session, gathered wherever its changes fall among others, headed by the people (the oldest writer first) with an 'Edited live together' badge _(recommended, built)_
  - [ ] Consecutive changes only, like the actor groups
  - [ ] Other:

- [ ] **A150. What do the new Changes strings say?** — built (task app-sync/22 · app/src/i18n/locales/*.json changes.session.*)
  Copy choice. It can be changed later.
  - [x] 'Edited live together' / 'Undo session' / 'Undo the live session of {people}' / 'Live session undone.' plus partial and nothing-undone toasts, written per market in all 12 catalogues _(recommended, built)_
  - [ ] Other wording
  - [ ] Other:

- [ ] **A151. More than 64 co-authors makes the core refuse every write for the rest of the session** — built (app/src/shell/editor/liveSession.ts:647)
  Review (behaviour): A write may name at most 64 co-authors (R-3.9.14), but up to 256 people can join a session. Nothing says which co-authors a write names when more than 64 people typed in it. The app now names the first 64 whose typing reached the page, sorted, so the write is not refused. The spec carries this as (assumed 2026-12-23, not confirmed) in R-3.6.177.
  - [x] Name the first 64 who typed (built) _(recommended, built)_
  - [ ] Name the 64 who typed most recently
  - [ ] Drop all co-authors and name only the session when there are more than 64
  - [ ] Raise MAX_COAUTHORS in the core and on the server
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/editor/liveSession.ts", "lens": "behaviour", "title": "More than 64 co-authors makes the core refuse every write for the rest of the session", "unit": "app-ui-editor"} -->

- [ ] **A152. Cancel or unticking keeps a reissued token whose role or scope the dialog widened** — built (app/src/shell/views/ConnectDialog.tsx:665)
  Review (security): Say agent:cursor already has a kept token on the server as a viewer for vault A. The user opens Connect for vault A (or vault B), picks 'Can edit', ticks 'Give agent:cursor its own sign-in' and goes to the review. ownSignIn calls issueToken, and the server replaces the old token with an editor token (scope A, or A+B) under a new id. Because `kept` is defined, issuedHere stays null since this change. The user then presses Cancel, or goes back, unticks the option and submits (`!wanted && issued === null` returns true). Either way the new editor or wider-scope token stays kept and in use. So the local agent's pushes that the server refused before (403 for a viewer) now go through, and it can reach vault B, even though the user never finished the setup. R-3.6.78 only says 'a token the agent had before the dialog is never forgotten there' (assumed 2026-12-23). It does not say whether the role and scope that token had before the dialog should come back. The regression test added in this change (ConnectDialog.test.tsx 'never forgets a token the agent had before the dialog that was reissued (read-only)') locks in the escalated token surviving Cancel.
  - [x] Option 2. Cancel and unticking leave the agent's own sign-in as it was before the dialog: remember the earlier token's role and vaults from the listing, and reissue with them on close or untick. A refused token that was renewed can keep the renewal, because that restores access the user granted earlier. Record it as an assumption in R-3.6.78 and change the read-only regression test to expect the viewer role back. _(recommended, built)_
  - [ ] Keep the reissued token with its new role and scope after Cancel or unticking (current behaviour)
  - [ ] On Cancel or unticking, reissue the agent's token with the role and vaults it had before the dialog, so the agent's access is unchanged
  - [ ] Ask the server for an existing agent's replacement token only once the setup is given, and refuse a name clash at the access step without issuing
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/views/ConnectDialog.tsx", "lens": "security", "title": "Cancel or unticking keeps a reissued token whose role or scope the dialog widened", "unit": "app-ui-tasks"} -->

- [ ] **A153. A push naming a co-author who has since left the vault is refused with 422, and the round stops on every later sync, so none of the device's changes reach the server** — built (crates/vault-core/src/sync/client.rs:798)
  Review (behaviour): Ana and Sam edit a note together in a live session. Before Ana's device syncs (it is offline, or the owner acts quickly), the owner removes Sam from the vault. Ana's next round works out the file's PushedBy from the history chain (attribution.rs pushed_by) and includes user:sam. allmend-server (http/sync.rs:298) refuses it with 422 validation_failed (NotAMember). In client.rs the `outcome => outcome.map_err(refused_write)?` arm ends the round with SyncError::Transport. is_retried says false. Every later round lists the same op with the same chain, because the base never moves, and gets the same refusal. Batches are grouped by PushedBy and the round returns at the first refusal, so Ana's other changes queued behind it are blocked as well. The claim path in confirm.rs push_one fails in the same way. R-3.9.14 and R-3.6.177 say the server refuses non-members, but neither the spec nor decision 2026-12-23-a-live-session-s-writes-carry-co-authors... says what the client should do then. Each answer is user-visible: the change could lose its credit, or its sync could stay blocked.
  - [x] Option 4: before the push, filter co-authors against the cached member list (learn_members). If the server still refuses with 422 validation_failed, retry once without co-authors (option 2). Add a regression test against MemoryServer with a co-author it treats as a non-member, showing the push still commits and the other batches follow. _(recommended, built)_
  - [ ] Current: the round fails on every sync from then on, and the device's changes stay unpushed until someone edits history or re-adds the co-author
  - [ ] When a push stating co-authors is refused with 422 validation_failed, retry that batch once with the session but no co-authors (the person's own change), and report that the co-authors were left out
  - [ ] When it is refused, push it as a plain change (no co-authors, no session)
  - [ ] Ask the server which co-authors are members (the members list the client already caches) and push only those, falling back to option 2 if it is still refused
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/client.rs", "lens": "behaviour", "title": "A push naming a co-author who has since left the vault is refused with 422, and the round stops on every later sync, so none of the device's changes reach the server", "unit": "vault-core-sync"} -->

- [ ] **A154. Co-author refusal is handled only by the all-or-nothing retry; the member-list filter from the chosen Option 4 is missing, so co-authors who are still members lose their credit** — built (crates/vault-core/src/sync/client.rs:851)
  Review (behaviour): The suggested fix (check co-authors against the cached member list) can't be built: R-3.1.82 says the member cache never holds an account id, and co-authors are `user:<id>`. What I built instead: when a push is refused, the client asks the server's members list (GET /vaults/{id}/members, user_id), keeps that list only in memory, and pushes again naming only the co-authors who are still members. Only if that is refused too, nobody is left, or the list can't be fetched does it push with no co-authors. A file pushed with some of its co-authors left out is not reported in `uncredited`.
  - [x] On a refusal, ask the server's member list, keep only listed co-authors, then fall back to pushing with no co-authors (built) _(recommended, built)_
  - [ ] Store account ids in the member cache and filter before every push
  - [ ] Drop every co-author on any refusal (previous behaviour)
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/client.rs", "lens": "behaviour", "title": "Co-author refusal is handled only by the all-or-nothing retry; the member-list filter from the chosen Option 4 is missing, so co-authors who are still members lose their credit", "unit": "vault-core-sync"} -->

- [ ] **A155. When the token listing fails before issuing, a widened token stays after Cancel** — built (app/src/shell/views/ConnectDialog.tsx:364)
  Review (behaviour): If the server's token list can't be read just before the agent's own sign-in is issued, the dialog can't know which earlier token it would replace. The old behaviour issued the token anyway. Now the dialog asks for the list once more, and if that also fails it issues nothing and shows the failure at the option.
  - [x] Ask the list once more; if it still fails, issue nothing and show the failure (built) _(recommended, built)_
  - [ ] Issue anyway and assume the agent had a token (previous behaviour; Cancel could leave more access)
  - [ ] Refuse at once with no second try
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/views/ConnectDialog.tsx", "lens": "behaviour", "title": "When the token listing fails before issuing, a widened token stays after Cancel", "unit": "app-ui-tasks"} -->

- [ ] **A156. How does the desktop page reach the live stream, presence and relay, given the device token stays in the shell?** — built (task app-sync/23 · app/src-tauri/src/live.rs; app/src/platform/live.ts; docs/decisions/2026-12-23-desktop-live-co-editing-goes-through-the-shell-it-holds-the-.md)
  This is a technical choice, recorded as a decision. Giving the page the token would skip certificate pinning (R-3.4.33). A Channel can't be driven from the mock-runtime tests.
  - [x] The shell opens the stream with the device's sign-in and forwards presence, relay and resync (and `closed` when the stream ends) to the page as `shell://live` events, keyed by participant. Typed commands handle presence and relay (built). _(recommended, built)_
  - [ ] Give the page the device token and let it call the server directly with fetch
  - [ ] A generic command that lets the page fetch through the shell
  - [ ] A Tauri Channel per stream instead of events
  - [ ] Other:

- [ ] **A157. How quickly does a stream the page closes end on the server?** — built (task app-sync/23 · app/src-tauri/src/live.rs live_close)
  The shell's TLS client is reqwest's blocking client, and a read in progress can't be interrupted.
  - [x] The page stops hearing it at once. The blocking read ends at the server's next keep-alive, within 15 s. The page announces 'no note open' first, so others see the person leave right away (built). _(recommended, built)_
  - [ ] Use an async HTTP client so the shell can abort the connection at once
  - [ ] Other:

- [ ] **A158. Where is the 'Show others which note I have open' switch kept on the desktop?** — built (task app-sync/23 · docs/SPEC.md R-3.6.178; app/src/core/live.ts sharePresence)
  Until now the spec only described the web app. The setting is unchanged; Settings → Accounts now shows it on the desktop too.
  - [x] Per computer, in the web view's storage, the same mechanism as per browser on the web (built) _(recommended, built)_
  - [ ] In the shell's config, next to the accounts
  - [ ] Other:

- [ ] **A159. What error does the desktop return when asked to open a live stream for a vault that isn't on a server?** — built (task app-sync/23 · app/src-tauri/src/live.rs live_open)
  The UI never shows this error; the hub only opens streams for vaults that are live targets.
  - [x] The existing `notConnected` code (built) _(recommended, built)_
  - [ ] A new `local` code, which would need wording in all twelve catalogues
  - [ ] Other:

- [ ] **A160. The new behaviour on Cancel (stay open, show the failure, close on a second Cancel) is not in the spec** — built (app/src/shell/views/ConnectDialog.tsx:713)
  Review (contracts): What Connect's Cancel does when it cannot forget the token the dialog issued, or give back the one it replaced (the server does not answer). R-3.6.78 does not say.
  - [x] The dialog stays open on the details step and says agent:<name> still has the sign-in chosen there on <server>, to revoke under Server tokens. The next Cancel closes and leaves the token as it is. Changing the option, name or access, or submitting the step again, makes the next Cancel try again (built) _(recommended, built)_
  - [ ] Every Cancel tries again, and the dialog closes only once the token has been given back or forgotten (with the server down, the user can't close it)
  - [ ] Close at once and show the failure somewhere else, such as a toast or Server tokens
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/views/ConnectDialog.tsx", "lens": "contracts", "title": "The new behaviour on Cancel (stay open, show the failure, close on a second Cancel) is not in the spec", "unit": "app-ui-tasks"} -->

## Settled

- A5. Task app-sync/02 has to write the callout's local text into the sync merge's history record, but the code that builds that record is outside the task's owns. Can the task also own crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs, or should it be built without the record for now? → (a, recommended) Add crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs to the task's owns. In client.rs, `let note = MergeNote { resolutions: …, dropped_duplicates: … }` (about line 1278) becomes `let note = MergeNote::of(&merged);`. vault/tests.rs::losing_due gets `..MergeNote::default()`. Task 01 is built, and no other building task owns either file now. (changed from what was built) (agent, 2026-12-22) → docs/decisions/2026-12-22-task-app-sync-02-also-owns-the-sync-client-s-merge-record-ca.md (task app-sync/02)
- A137. The task can't be built inside the paths it owns. Should its `owns` be widened to cover the code that records, writes and shows a session's co-authors, or should the work be split into a second task that owns those paths? → Widen the task's owns to also cover crates/vault-core/src/vault, crates/vault-core/src/session, app/src/shell/editor and app/src/i18n/locales (recommended). The design I would build: ChangeRecord gets `coauthors: Vec<Actor>` and `session: Option<String>`, both left out when empty, kept by compaction, and covered by the round-trip proptest. The push body and the wire Change get optional `coauthors` and `session`. The server only accepts co-authors who are `user:` members of the vault, with a cross-vault isolation test. The client groups pushes by (actor, co-authors, session). Received records keep both fields. ChangeEntry carries both. The editor passes the session's participants and its id to the writer's saves. Changes groups a session's records under 'ana and sam' and undoes exactly those records through the existing undoChanges. (changed from what was built) (agent, 2026-12-23) → docs/decisions/2026-12-23-task-app-sync-22-also-owns-the-vault-and-session-history-wri.md (task app-sync/22)
- A115. Should the desktop app take part in live co-editing (presence and sessions)? → Desktop joins too, which needs its Tauri shell to carry the live stream and the relay (agent, 2026-12-23) → docs/decisions/2026-12-23-the-desktop-app-joins-live-co-editing-as-the-proposal-says-a.md (task app-sync/15)
