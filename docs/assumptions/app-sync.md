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

## Settled

- A5. Task app-sync/02 has to write the callout's local text into the sync merge's history record, but the code that builds that record is outside the task's owns. Can the task also own crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs, or should it be built without the record for now? → (a, recommended) Add crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs to the task's owns. In client.rs, `let note = MergeNote { resolutions: …, dropped_duplicates: … }` (about line 1278) becomes `let note = MergeNote::of(&merged);`. vault/tests.rs::losing_due gets `..MergeNote::default()`. Task 01 is built, and no other building task owns either file now. (changed from what was built) (agent, 2026-12-22) → docs/decisions/2026-12-22-task-app-sync-02-also-owns-the-sync-client-s-merge-record-ca.md (task app-sync/02)
