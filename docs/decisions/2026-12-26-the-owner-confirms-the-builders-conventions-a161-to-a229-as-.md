---
title: 'The owner confirms the builders'' conventions A161 to A229 as built'
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [docs/SPEC.md R-3.6.171, R-3.6.175, R-3.8.21, R-3.8.23, R-3.4.27, R-3.3.62]
tests: [the tests each item's task added]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/assumptions/app-sync.md
---

## Trigger

The owner walked through the open assumptions of app sync on 2026-12-26 ("Can you walk me
through the assumptions here?"), answered as multiple-choice questions in the session, grouped:
operator and accounts (14), storage quota (7), sign-out and agent tokens (9), upload progress and
the More badge (6), and the technical conventions (18, confirmed together: "Confirm all"). Every
answer was the option built, which was also the recommended one. A111 to A113 need real devices
and stay open.

## Decision

Each item below is confirmed as built; the spec states it without its assumed marker.

- **A161.** Is the badge on More (phone bar) a count or a dot? Confirmed: A count of the waiting decisions and conflicts
- **A162.** What do the Server page's new operator buttons say? Confirmed: The wording in R-3.6.175 (written per market in all 12 catalogues)
- **A163.** Is a cloud agent's token secret kept on this computer, and does closing Connect revoke it? Confirmed: Never kept here, shown once; closing the dialog doesn't revoke it (it is listed and revoked under Server tokens)
- **A164.** What counts towards the storage quota per account? Confirmed: Every stored blob of the vaults the account owns, once per vault, history versions included until GC removes them
- **A165.** Can the last operator give the role up? Confirmed: No: 409 last_operator, so a server always has an operator
- **A166.** Where does a sign-up mode set on the Server page live, and which wins over the config file? Confirmed: In the database; it wins over [signup] mode until set back to the config file's
- **A167.** What does disabling an account do? Confirmed: Every token of the account is refused (401) until it is enabled again; nothing is removed
- **A168.** What does removing an account take, and when is it refused? Confirmed: Its tokens and memberships go, history keeps its name; refused while the account owns a vault or is the last operator
- **A169.** Is an agent named as co-author of a device's merge checked against the agent's token? Confirmed: No: it is accepted as an actor the device vouches for, as the device's other agent changes are
- **A170.** Where does the 'Uploading N of M files' progress show? Confirmed: In the Upload dialog only, as a status line while the upload runs; the sidebar indicator and the vault's row just say syncing
- **A171.** What does 'files' count in N of M? Confirmed: The round's ops (each file put, deleted or moved), N pushed of M to push in this round
- **A172.** How is the line worded? Confirmed: 'Uploading {done} of {total} file(s)' in a status line, the button keeping 'Uploading…'
- **A173.** Which platforms should the image's notices cover for the server's crates? Confirmed: Linux x86-64 and ARM64 (x86_64-unknown-linux-gnu, aarch64-unknown-linux-gnu), the platforms of the distroless base, so one file holds for an image built on either
- **A174.** How should the smoke tell that the notices cover the server and the web app? Confirmed: Check that `tokio` (a server crate) and `react` (a web app package) are listed
- **A176.** What goes into the count? Confirmed: Only waiting decisions and conflicts (callouts plus sync and git conflicts), counted the way the drawer counts them
- **A177.** What does the badge look like and what does a screen reader hear? Confirmed: The existing .badge pill placed inline after 'More', and the button is read as 'More, N items need your attention' (new key nav.moreBadge, written for each of the 12 locales)
- **A178.** Does a deleted vault's storage still count until it is purged? Confirmed: No: a deleted vault's bytes count again when it is restored, as its place in the vault quota does, and a restore past the storage quota is refused
- **A179.** Is a transfer refused when the vault's bytes would take the new account owner past its storage quota? Confirmed: Yes, 403 quota_exceeded naming storage_per_account, and the vault stays where it was
- **A180.** Is a push ever refused for storage? Confirmed: No: the refusal comes at the upload; a push of contents already uploaded is never refused for storage
- **A184.** Can an operator take the operator role away from another operator, or only give up their own? Confirmed: Only their own: DELETE /server/accounts/{id}/operator works for the caller's own id; another operator's gets 403 forbidden
- **A185.** What do the role controls say? Confirmed: 'Make operator' (aria label 'Make {email} an operator'), 'Stop being operator', an 'Operator' marker in the account's detail line, and for the last operator 'You're the only operator. Make someone else an operator first.', written per market in all 12 catalogues
- **A186.** Should Make operator ask first, given that the operator who grants the role can never take it back? Confirmed: Have Make operator ask first, naming the email and saying the grant can't be taken back by you. This is the more restrictive choice and can be loosened later. Stop being operator can stay a single click, or ask too if the owner prefers.
- **A187.** Can an operator disable or remove their own account? Confirmed: No: 403 forbidden; another operator does it (so the operator acting always stays one who can sign in)
- **A188.** Can an operator disable or remove another operator? Confirmed: Yes; the actor is an enabled operator, so a server always keeps one who can sign in
- **A189.** What does a disabled account see when it signs in? Confirmed: invalid_credentials, the same answer as a wrong password
- **A190.** What happens to the deleted vaults (waiting for their 30-day purge) of an account that is removed? Confirmed: They can no longer be restored and are purged by the next GC pass; the removing operator holds them until then
- **A191.** Do the open invites a removed account sent stay open? Confirmed: No, they go with the account
- **A192.** Does Disable ask first, as Remove does? Confirmed: No: Disable and Enable act at once (reversible); only Remove asks
- **A193.** How does the operator change the sign-up mode? Confirmed: A dropdown: Anyone / Only people with an invitation, in place of the read-only line
- **A194.** Open invites sent by a disabled account can still be accepted, including to sign up where sign-up is closed Confirmed: Option 2. It is the more restrictive choice, it matches 'nothing of it is removed' and 'refused until it is enabled again', and it can be loosened later. Add `AND creator not disabled` to the invite lookups used by accept and sign-up, and record the rule in R-3.8.23.
- **A195.** When the server logs this computer out but fails to revoke one of its agent tokens, does the sign-out count as 'server told'? Confirmed: No: it counts as not told, and the app shows its existing 'server couldn't be reached' note
- **A196.** Should the 'Signed out, server couldn't be reached' note also mention the agent tokens left on the server? Confirmed: Leave the wording unchanged (it names only the device)
- **A197.** When the server rejects this computer's token as no longer valid (401) and the app forgets the sign-in, should it also forget the agent tokens? Confirmed: No: only an explicit sign-out forgets them
- **A198.** Does the cloud agent's name field start empty or with a default name? Confirmed: Empty: the user types the agent's name, and Create token stays disabled until it is a valid token name
- **A199.** Can one visit to the cloud step create more than one token? Confirmed: Yes: each token is shown under its server's address, and the form clears so another can be made
- **A200.** Where does the token form sit, and which vault does it start on? Confirmed: Below the addresses and notes, as an "An agent that can't sign in" part; it starts on the open vault when that vault syncs, and offers a vault choice when several open vaults sync
- **A201.** Is this offered only in the desktop app? Confirmed: Only the desktop app (the platform call is optional, and the web adapter doesn't offer it)
- **A205.** Should the quota error carry the body's `quota` and `limit` through the transport and the sync error, as the brief asks? Confirmed: Carry only the code (`Server { 403, "quota_exceeded" }` becomes `SyncError::Quota`); the wording names no number
- **A206.** After a quota refusal, should the 5-minute runner round keep trying? Confirmed: No: wait for the next edit, server event or Sync now, as other refusals do (R-3.4.26)
- **A207.** What does the vault's sync line say for a round past the storage quota? Confirmed: en-US: "Your account is at the storage limit this server sets, so your edits weren't uploaded. They're kept on this device until there's space again." (written per market in all 12 catalogues)
- **A208.** Does a link's first-sync check stay on after a quota refusal? Confirmed: Yes: the quota passes once space is freed, so the link's check carries on in the next round
- **A209.** sync.errorQuota tells a member of a shared vault that *their* account is full, but the storage quota is the vault owner's Confirmed: One neutral wording that names the account that owns the vault ("The account that owns this vault is at the storage limit this server sets…"), in all 12 locales
- **A210.** A sign-out that told the server and forgot the sign-in still fails when one agent token can't be forgotten, and the retry then says 'server not told' Confirmed: Report the sign-out as told (Ok(true)), log a warning, and forget the leftover agent token at the next sign-out
- **A211.** How does the CLI report a certificate that the check refuses? Confirmed: Exit 6 with CertificateProblem::describe(); for a self-signed or changed certificate it adds that the CLI accepts no certificate itself and that you compare the fingerprint and accept it when signing in to the server in the desktop app
- **A212.** Should the CLI keep following redirects from a sync server now that it uses the app's check? Confirmed: Yes: reqwest's default redirects as before, but https-only for an https:// server (never from https to http)
- **A213.** Does the login's domain or email lookup also honour pins? Confirmed: No: OS trust only, as in the app (no pin is ever kept for a domain)
- **A214.** Should the OS verifier's error-level log of each refused certificate be suppressed? Confirmed: Yes: the CLI's subscriber drops rustls_platform_verifier error-level events and keeps its warnings
- **A215.** Is every agent whose own unpushed work a merge took in named as a co-author, or only agents whose sign-in is currently refused (held)? Confirmed: Every agent whose own unpushed work alone made up the local side of the merge, held or not (built)
- **A216.** Is the agent still named when a person also edited the file before the merge? Confirmed: No: only when the local side was that one agent's work alone, as R-3.4.27 already decides (built)
- **A217.** Does the retry that drops co-authors no longer in the vault keep the agent co-author? Confirmed: Yes for the retry that keeps the members still listed (an agent is not a member); the last retry, without any co-authors, drops it too, as R-3.9.14 says (built)
- **A218.** How is the storage limit worded on the Server page? Confirmed: "Each account can store up to {size}." with the app's byte units (formatSize: KB/MB/GB in the locale's number format, base 1024)
- **A219.** What does the page show when a server's /info doesn't mention storage_per_account (a server older than the storage quota)? Confirmed: No storage limit, nothing shown (serde default None in vault-core, null in decodeServerInfo)
- **A220.** What does the desktop Server page do if the shell's page lacks userId or an account's operator/disabled flag? Confirmed: Reject it as a malformed shell reply (internal, reported)
- **A221.** A storage limit above 2^53 bytes makes the app treat the server's whole GET /info as unreadable Confirmed: Server refuses a value above 2^53-1 at start (built)
- **A223.** Which MCP error code does a claim or release refused because of the server's certificate get? Confirmed: `sync_error`, with the CLI's wording of the certificate problem (built)
- **A224.** What does the MCP's message say around the CLI's certificate wording? Confirmed: "the vault's sync server was not trusted: <CLI wording>; nothing was claimed or released" (built)
- **A225.** How should the web accounts UI word a Link or Open whose first round fails with the quota code? Confirmed: As the server's quota refusal (code `refused`, field `quota`, serverCode `quota_exceeded`, so `accounts.error.quota`), as the desktop shell's Upload refusal
- **A226.** Should the merge's agent credit follow a rename that history did not record, such as an outside `mv` of the changed file (which the scan sees as a delete plus a new file)? Confirmed: No. Only renames history recorded (made through the app, CLI or MCP) are followed. After an outside mv the old path's note goes with its delete, and the file at the new path goes out as the device's alone.
- **A227.** When a binary clash keeps the agent's local version as the conflict copy, should the copy's record in this device's history name the agent too? Confirmed: Yes. The copy's local record names the agent as co-author, matching what the push does.
- **A228.** In a note's 'Linked from' list, does each entry's excerpt show its line as plain text (links as their text, markers and tokens dropped, no [[…]])? Confirmed: Yes: as the link card shows a line, the same as a task's 'mentioned in' (built)
- **A229.** When a Decision or Section block would make a following indented line read as its last step, is the insert refused with nothing written? Confirmed: Yes: refused, nothing written (R-3.6.99), so no other line changes how it reads (built)

## Alternatives turned down

Each item's other options, as listed in docs/assumptions/app-sync.md before it was settled (git
history keeps the list).
