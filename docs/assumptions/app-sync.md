# Assumptions: App sync — the desktop and web apps sign in to a sync server and keep their vaults in sync

Proposal: [docs/proposals/app-sync.md](../proposals/app-sync.md) · its tasks: `discipline tasks list --proposal app-sync`

<!-- Questions the spec didn't settle while the proposal was built. Each was built on the recommended option
(ticked), unless it is marked blocking. To answer, tick the question: with the ticked option unchanged it
confirms what was built; tick another option instead (and untick the built one), or "Other:" with a few
words, to have it changed. Agents process answered questions into decisions and move them to Settled.
Reference: /discipline:working, "Deciding, assuming, asking". -->

## Open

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

- [ ] **A161. Is the badge on More (phone bar) a count or a dot?** — built (task app-sync/31 · docs/SPEC.md R-3.6.171)
  The owner chose 'Dot or count' on 2026-12-25 (A70) without saying which.
  - [x] A count of the waiting decisions and conflicts _(recommended, built)_
  - [ ] A dot only
  - [ ] Other:

- [ ] **A162. What do the Server page's new operator buttons say?** — built (task app-sync/34 · docs/SPEC.md R-3.6.175)
  Copy choice for the account actions the owner asked for (A81).
  - [x] The wording in R-3.6.175 (written per market in all 12 catalogues) _(recommended, built)_
  - [ ] Other wording
  - [ ] Other:

- [ ] **A163. Is a cloud agent's token secret kept on this computer, and does closing Connect revoke it?** — built (task app-sync/36 · docs/SPEC.md R-3.6.78)
  The owner asked for a token shown once to copy (A134).
  - [x] Never kept here, shown once; closing the dialog doesn't revoke it (it is listed and revoked under Server tokens) _(recommended, built)_
  - [ ] Revoke it when the dialog is closed before the user confirms they copied it
  - [ ] Other:

- [ ] **A164. What counts towards the storage quota per account?** — built (task app-sync/32 · docs/SPEC.md R-3.8.21)
  The owner asked for a storage quota (A73).
  - [x] Every stored blob of the vaults the account owns, once per vault, history versions included until GC removes them _(recommended, built)_
  - [ ] Only the current files' sizes
  - [ ] Other:

- [ ] **A165. Can the last operator give the role up?** — built (task app-sync/33 · docs/SPEC.md R-3.8.23)
  Follows from the owner's A80 answer (reduce the bus factor).
  - [x] No: 409 last_operator, so a server always has an operator _(recommended, built)_
  - [ ] Yes: the server then falls back to the first account
  - [ ] Other:

- [ ] **A166. Where does a sign-up mode set on the Server page live, and which wins over the config file?** — built (task app-sync/34 · docs/SPEC.md R-3.8.23, R-3.8.2)
  The owner asked that the operator can change the sign-up mode from the app (A81).
  - [x] In the database; it wins over [signup] mode until set back to the config file's _(recommended, built)_
  - [ ] The config file always wins; the page only shows it
  - [ ] Other:

- [ ] **A167. What does disabling an account do?** — built (task app-sync/34 · docs/SPEC.md R-3.8.23)
  Account management asked for in A81.
  - [x] Every token of the account is refused (401) until it is enabled again; nothing is removed _(recommended, built)_
  - [ ] Also revoke its tokens, so enabling needs a new sign-in
  - [ ] Other:

- [ ] **A168. What does removing an account take, and when is it refused?** — built (task app-sync/34 · docs/SPEC.md R-3.8.23)
  Account management asked for in A81.
  - [x] Its tokens and memberships go, history keeps its name; refused while the account owns a vault or is the last operator _(recommended, built)_
  - [ ] Also remove the vaults it owns
  - [ ] Other:

- [ ] **A169. Is an agent named as co-author of a device's merge checked against the agent's token?** — built (task app-sync/38 · docs/SPEC.md R-3.9.14)
  Follows the owner's A145 answer: the held agent is credited as co-author of the merge.
  - [x] No: it is accepted as an actor the device vouches for, as the device's other agent changes are _(recommended, built)_
  - [ ] Yes: only an agent with an active token may be named
  - [ ] Other:

- [ ] **A170. Where does the 'Uploading N of M files' progress show?** — built (task app-sync/26 · app/src/shell/settings/VaultSync.tsx (ServerVaultDialog))
  The spec (R-3.6.170) puts it under Upload. The row and popover come from SyncDetails/SyncStateLine, which this task doesn't own.
  - [x] In the Upload dialog only, as a status line while the upload runs; the sidebar indicator and the vault's row just say syncing _(recommended, built)_
  - [ ] Also in the sidebar's sync popover and the vault's row in Settings → Vaults
  - [ ] Other:

- [ ] **A171. What does 'files' count in N of M?** — built (task app-sync/26 · crates/vault-core/src/sync/client.rs (with_push_progress))
  The owner's wording is files, and the round batches by ops. M can grow if a file is edited during the round, or shrink if the server refuses one as too large.
  - [x] The round's ops (each file put, deleted or moved), N pushed of M to push in this round _(recommended, built)_
  - [ ] Bytes uploaded, or blobs only
  - [ ] Other:

- [ ] **A172. How is the line worded?** — built (task app-sync/26 · app/src/i18n/locales/*.json vaultSync.uploadProgress)
  Wording that can be changed later; the translations are written per market (for example de 'N von M Dateien hochgeladen').
  - [x] 'Uploading {done} of {total} file(s)' in a status line, the button keeping 'Uploading…' _(recommended, built)_
  - [ ] The button's label replaced by the count
  - [ ] Other:

- [ ] **A173. Which platforms should the image's notices cover for the server's crates?** — built (task app-sync/29 · app/scripts/notices.ts IMAGE_TARGETS; docs/SPEC.md R-3.8.19)
  The Dockerfile names no platform; `make image` builds for the host. Covering both architectures can only list more crates than one build uses, never fewer.
  - [x] Linux x86-64 and ARM64 (x86_64-unknown-linux-gnu, aarch64-unknown-linux-gnu), the platforms of the distroless base, so one file holds for an image built on either _(recommended, built)_
  - [ ] Only the platform of the machine building the image
  - [ ] Other:

- [ ] **A174. How should the smoke tell that the notices cover the server and the web app?** — built (task app-sync/29 · deploy/smoke.sh, the step that checks the image's THIRD-PARTY-NOTICES.txt)
  The complete check against cargo tree and the lockfiles already runs in the build. The smoke only guards the copy into the runtime image and that both halves are there.
  - [x] Check that `tokio` (a server crate) and `react` (a web app package) are listed _(recommended, built)_
  - [ ] Only check that the file exists and is not empty
  - [ ] Other:

- [ ] **A175. Is the badge on More a count or a dot?** — built (task app-sync/31 · app/src/shell/layout/PhoneBar.tsx (More's label); docs/SPEC.md R-3.6.171; already listed as docs/assumptions/app-sync.md#a161)
  The owner answered A70 with 'a dot or count' and didn't say which. A161 was already recorded and marked (assumed 2026-12-25, not confirmed) in the spec.
  - [x] A count of the waiting decisions plus the open conflicts _(recommended, built)_
  - [ ] A dot only
  - [ ] Other:

- [ ] **A176. What goes into the count?** — built (task app-sync/31 · app/src/shell/layout/PhoneBar.tsx useAttention)
  The answer names only waiting decisions and conflicts. The drawer also shows an unreviewed-changes count and an unavailable-vault indicator.
  - [x] Only waiting decisions and conflicts (callouts plus sync and git conflicts), counted the way the drawer counts them _(recommended, built)_
  - [ ] Also unreviewed changes and unavailable vaults
  - [ ] Other:

- [ ] **A177. What does the badge look like and what does a screen reader hear?** — built (task app-sync/31 · app/src/shell/layout/PhoneBar.tsx; app/src/i18n/locales/*.json nav.moreBadge; docs/SPEC.md R-3.6.171)
  styles.css is outside this task's paths, so I reused the badge style the sidebar already has.
  - [x] The existing .badge pill placed inline after 'More', and the button is read as 'More, N items need your attention' (new key nav.moreBadge, written for each of the 12 locales) _(recommended, built)_
  - [ ] A dot over the icon, which needs new CSS in styles.css (outside this task's paths)
  - [ ] Other:

- [ ] **A178. Does a deleted vault's storage still count until it is purged?** — built (task app-sync/32 · crates/allmend-server/src/db/quotas.rs OWNED_BYTES; docs/SPEC.md R-3.8.21)
  The store keeps a deleted vault's blobs until its purge (30 days). Counting them would leave an account that deletes a vault to make room blocked until then.
  - [x] No: a deleted vault's bytes count again when it is restored, as its place in the vault quota does, and a restore past the storage quota is refused _(recommended, built)_
  - [ ] Yes: its bytes count until the purge, so a restore never passes the quota
  - [ ] Other:

- [ ] **A179. Is a transfer refused when the vault's bytes would take the new account owner past its storage quota?** — built (task app-sync/32 · crates/allmend-server/src/db/vaults.rs transfer_vault; docs/SPEC.md R-3.8.21)
  The spec listed transfers only under the vault quota. Without the check, a transfer would let an account hold more than its quota.
  - [x] Yes, 403 quota_exceeded naming storage_per_account, and the vault stays where it was _(recommended, built)_
  - [ ] No: only the vault quota applies to a transfer
  - [ ] Other:

- [ ] **A180. Is a push ever refused for storage?** — built (task app-sync/32 · crates/allmend-server/src/sync.rs put_blob; docs/SPEC.md R-3.8.21)
  The spec listed 'a push' among the storage refusals, but a push stores no bytes of its own: its contents are uploaded, and counted, first. A blob the vault already has is never refused, so a retry or a re-upload always passes.
  - [x] No: the refusal comes at the upload; a push of contents already uploaded is never refused for storage _(recommended, built)_
  - [ ] Also check the account's storage again on every push (refusing pushes once an operator has lowered the quota below what is stored)
  - [ ] Other:

- [ ] **A181. Does a deleted vault's storage still count until it is purged?** — built (task app-sync/32 · crates/allmend-server/src/db/quotas.rs (OWNED_BYTES), crates/allmend-server/src/db/vaults.rs restore_vault; docs/SPEC.md R-3.8.21; docs/assumptions/app-sync.md#a178)
  The store keeps a deleted vault's blobs for 30 days. Counting them would leave an account that deletes a vault to make room blocked until the purge.
  - [x] No: its bytes count again when it is restored (as its place in the vault quota does), and a restore past the storage quota is refused _(recommended, built)_
  - [ ] Yes: its bytes count until the purge, so a restore never passes the quota
  - [ ] Other:

- [ ] **A182. Is a transfer refused when the vault's bytes would take the new account owner past its storage quota?** — built (task app-sync/32 · crates/allmend-server/src/db/vaults.rs transfer_vault; docs/SPEC.md R-3.8.21; docs/assumptions/app-sync.md#a179)
  The spec listed transfers only under the vault quota. Without this check, a transfer could let an account hold more than its quota.
  - [x] Yes: 403 quota_exceeded naming storage_per_account, and the vault stays where it was _(recommended, built)_
  - [ ] No: only the vault quota applies to a transfer
  - [ ] Other:

- [ ] **A183. Is a push ever refused for storage?** — built (task app-sync/32 · crates/allmend-server/src/sync.rs put_blob; docs/SPEC.md R-3.8.21 (reworded from 'a push, a blob upload or an import'); docs/assumptions/app-sync.md#a180)
  A push stores no bytes of its own: its contents are uploaded, and counted, first.
  - [x] No: the refusal comes at the upload; a push of contents already uploaded is never refused for storage _(recommended, built)_
  - [ ] Also check the account's storage on every push, refusing pushes once an operator has lowered the quota below what is stored
  - [ ] Other:

- [ ] **A184. Can an operator take the operator role away from another operator, or only give up their own?** — built (task app-sync/33 · crates/allmend-server/src/http/operators.rs (stop_being_operator); docs/SPEC.md R-3.8.23; app/src/shell/settings/ServerPanel.tsx (Stop being operator only on your own row))
  The owner's answer (A80) and R-3.8.23 say an operator can make others operators and stop being one; they don't say whether one operator can remove another. Only-yourself is the conservative choice: nobody loses the role without acting themselves.
  - [x] Only their own: DELETE /server/accounts/{id}/operator works for the caller's own id; another operator's gets 403 forbidden _(recommended, built)_
  - [ ] Any operator can remove any other operator's role (the last one still can't go)
  - [ ] Other:

- [ ] **A185. What do the role controls say?** — built (task app-sync/33 · app/src/i18n/locales/*.json server.operator.*)
  Wording only, easy to change later. It follows the button names already in R-3.6.175 (whose wording is assumption A162, task app-sync/34).
  - [x] 'Make operator' (aria label 'Make {email} an operator'), 'Stop being operator', an 'Operator' marker in the account's detail line, and for the last operator 'You're the only operator. Make someone else an operator first.', written per market in all 12 catalogues _(recommended, built)_
  - [ ] Other wording
  - [ ] Other:

- [ ] **A186. Should Make operator ask first, given that the operator who grants the role can never take it back?** — built (app/src/shell/settings/ServerPanel.tsx:91)
  Review (security): Make operator gives server-wide operator rights the moment it is clicked. It is one button per account row in a list of email addresses. Under R-3.8.23 only the new operator can give the role up (`DELETE` is own-id only, 403 for another's), so clicking the wrong row hands a stranger permanent rights to see every account, disable or remove accounts and change sign-up, and nobody can undo it. Stop being operator likewise locks the user out of the operator role at once with no confirmation. R-3.6.175 says only that Remove 'asks first'. The buttons and their words are assumption a162, so the documents don't settle whether these two ask.
  - [x] Have Make operator ask first, naming the email and saying the grant can't be taken back by you. This is the more restrictive choice and can be loosened later. Stop being operator can stay a single click, or ask too if the owner prefers. _(recommended, built)_
  - [ ] No confirmation for either button (current behaviour)
  - [ ] Make operator asks first, naming the account and saying that only that person can give the role up; Stop being operator acts at once
  - [ ] Both ask first
  - [ ] Other:
  <!-- review: {"file": "app/src/shell/settings/ServerPanel.tsx", "lens": "security", "title": "Should Make operator ask first, given that the operator who grants the role can never take it back?", "unit": "app-ui"} -->

- [ ] **A187. Can an operator disable or remove their own account?** — built (task app-sync/34 · crates/allmend-server/src/db/admin.rs (checked_other); docs/SPEC.md R-3.8.23; app/src/shell/settings/ServerPanel.tsx (no buttons on one's own row))
  Self-removal would also leave nobody to hold the account's deleted vaults until their purge. The spec only said neither action applies to the last operator.
  - [x] No: 403 forbidden; another operator does it (so the operator acting always stays one who can sign in) _(recommended, built)_
  - [ ] Yes, unless they are the last operator who can sign in
  - [ ] Other:

- [ ] **A188. Can an operator disable or remove another operator?** — built (task app-sync/34 · crates/allmend-server/src/db/admin.rs; docs/SPEC.md R-3.8.23)
  The owner wants the role shared to reduce the bus factor, so co-operators can deal with one who has left. It is in tension with the A184 rule that an operator never takes the role from another.
  - [x] Yes; the actor is an enabled operator, so a server always keeps one who can sign in _(recommended, built)_
  - [ ] No: the other operator has to step down first
  - [ ] Other:

- [ ] **A189. What does a disabled account see when it signs in?** — built (task app-sync/34 · crates/allmend-server/src/http/accounts.rs authenticate_password; crates/allmend-server/src/db/users.rs sign_in_account; docs/SPEC.md R-3.8.23)
  A distinct code would need new wording in every sign-in flow, including the desktop shell, which is outside this task.
  - [x] invalid_credentials, the same answer as a wrong password _(recommended, built)_
  - [ ] A distinct account_disabled code, given only after the correct password
  - [ ] Other:

- [ ] **A190. What happens to the deleted vaults (waiting for their 30-day purge) of an account that is removed?** — built (task app-sync/34 · crates/allmend-server/src/db/admin.rs remove_account; crates/allmend-server/src/db/vaults.rs vaults_due_for_purge; docs/SPEC.md R-3.8.12, R-3.8.23)
  vaults.owner_id references users without a cascade. No client lists deleted vaults, and only the removed account could have restored them.
  - [x] They can no longer be restored and are purged by the next GC pass; the removing operator holds them until then _(recommended, built)_
  - [ ] Removal is refused until they are purged
  - [ ] They pass to the removing operator, who can still restore them for the rest of the 30 days
  - [ ] Other:

- [ ] **A191. Do the open invites a removed account sent stay open?** — built (task app-sync/34 · crates/allmend-server/src/db/admin.rs remove_account; docs/SPEC.md R-3.8.23; the removeBody string)
  invites.created_by already cascades on delete, so keeping them would need a schema change.
  - [x] No, they go with the account _(recommended, built)_
  - [ ] Yes, they stay usable
  - [ ] Other:

- [ ] **A192. Does Disable ask first, as Remove does?** — built (task app-sync/34 · app/src/shell/settings/ServerPanel.tsx (ManageButtons, AskFirst))
  Belongs to A162, the page's buttons and their words.
  - [x] No: Disable and Enable act at once (reversible); only Remove asks _(recommended, built)_
  - [ ] Both ask
  - [ ] Other:

- [ ] **A193. How does the operator change the sign-up mode?** — built (task app-sync/34 · app/src/shell/settings/ServerPanel.tsx SignupChooser; server.signup.choose* strings)
  Choosing the config file's mode stores nothing, so the config file applies again (A166).
  - [x] A dropdown: Anyone / Only people with an invitation, in place of the read-only line _(recommended, built)_
  - [ ] Two buttons, or a toggle
  - [ ] Other:

- [ ] **A194. Open invites sent by a disabled account can still be accepted, including to sign up where sign-up is closed** — built (crates/allmend-server/src/http/invites.rs:201)
  Review (behaviour): R-3.8.23 lists what disabling stops: signing in, device tokens, sessions, and agent tokens including OAuth refresh tokens. It says nothing about the invites the account sent. Every token lookup now filters on `users.disabled_at` (devices.rs:96, agents.rs:358/423, oauth.rs:353, users.rs:122), but invite acceptance and invite-backed sign-up (`invited()` in accounts.rs) do not. So an operator who disables an abusive account does not stop the open invites it handed out. Anyone holding one can still join that account's vaults. Where sign-up is closed (R-3.8.2) they can still create an account on the server. Removal deletes those invites (admin.rs), so disabling and removing treat them differently. Nothing in the spec, the decisions (2026-12-25-a-disabled-account-is-a-column-on-users-...) or task app-sync/34 covers this.
  - [x] Option 2. It is the more restrictive choice, it matches 'nothing of it is removed' and 'refused until it is enabled again', and it can be loosened later. Add `AND creator not disabled` to the invite lookups used by accept and sign-up, and record the rule in R-3.8.23. _(recommended, built)_
  - [ ] Current: a disabled account's open invites still work, both for joining a vault and for signing up
  - [ ] Refuse invites created by a disabled account while it is disabled, answered as a closed or unknown invite, and keep them so they work again once it is enabled (nothing removed)
  - [ ] Revoke the account's open invites when it is disabled
  - [ ] Other:
  <!-- review: {"file": "crates/allmend-server/src/http/invites.rs", "lens": "behaviour", "title": "Open invites sent by a disabled account can still be accepted, including to sign up where sign-up is closed", "unit": "vaultd-http"} -->

- [ ] **A195. When the server logs this computer out but fails to revoke one of its agent tokens, does the sign-out count as 'server told'?** — built (task app-sync/35 · crates/vault-core/src/sync/account/api.rs (sign_out); docs/SPEC.md R-3.4.32)
  Reporting not told is the cautious choice because the agent token still works on the server. The cost is that in this rare case the note's line that the device stays in the account's list is wrong.
  - [x] No: it counts as not told, and the app shows its existing 'server couldn't be reached' note _(recommended, built)_
  - [ ] Yes: only the logout itself counts
  - [ ] Other:

- [ ] **A196. Should the 'Signed out, server couldn't be reached' note also mention the agent tokens left on the server?** — built (task app-sync/35 · app/src/i18n/locales/*.json accounts.signedOutNotTold; app/src/shell/settings/Accounts.tsx)
  The current wording makes no claim about agents, so it isn't wrong. Changing it would mean passing a new field through app/src/platform/accounts.ts, which this task doesn't own.
  - [x] Leave the wording unchanged (it names only the device) _(recommended, built)_
  - [ ] Add that the agents' sign-ins stay in Settings → Agents until revoked from another device, in all 12 locales
  - [ ] Other:

- [ ] **A197. When the server rejects this computer's token as no longer valid (401) and the app forgets the sign-in, should it also forget the agent tokens?** — built (task app-sync/35 · app/src-tauri/src/accounts/mod.rs forget_refused; AccountStore::forget_sign_in)
  The owner's answer covers signing out. Agent tokens stay valid on the server after the device token is revoked, and forgetting them here without revoking them would leave them on the server with nothing on this computer to show they exist.
  - [x] No: only an explicit sign-out forgets them _(recommended, built)_
  - [ ] Yes: forget them whenever the sign-in is forgotten
  - [ ] Other:

- [ ] **A198. Does the cloud agent's name field start empty or with a default name?** — built (task app-sync/36 · app/src/shell/views/ConnectDialog.tsx (CloudConnect); docs/SPEC.md R-3.6.78)
  The brief says to issue for the agent's name but gives no default for a hosted agent.
  - [x] Empty: the user types the agent's name, and Create token stays disabled until it is a valid token name _(recommended, built)_
  - [ ] A default such as "cloud" or the provider's name
  - [ ] Other:

- [ ] **A199. Can one visit to the cloud step create more than one token?** — built (task app-sync/36 · app/src/shell/views/ConnectDialog.tsx (CloudConnect); docs/SPEC.md R-3.6.78)
  The spec says the secret is shown once beside the address, and says nothing about issuing several.
  - [x] Yes: each token is shown under its server's address, and the form clears so another can be made _(recommended, built)_
  - [ ] One token per visit, then the form is hidden
  - [ ] Other:

- [ ] **A200. Where does the token form sit, and which vault does it start on?** — built (task app-sync/36 · app/src/shell/views/ConnectDialog.tsx (CloudConnect))
  The spec says "the vault and access chosen there" without saying how they are chosen.
  - [x] Below the addresses and notes, as an "An agent that can't sign in" part; it starts on the open vault when that vault syncs, and offers a vault choice when several open vaults sync _(recommended, built)_
  - [ ] A separate step after the address
  - [ ] Other:

- [ ] **A201. Is this offered only in the desktop app?** — built (task app-sync/36 · app/src/platform/accounts.ts (issueCloudAgentToken); app/src/platform/web.ts unchanged)
  R-3.6.78 says Connect is desktop-only on the web.
  - [x] Only the desktop app (the platform call is optional, and the web adapter doesn't offer it) _(recommended, built)_
  - [ ] The web app too
  - [ ] Other:

- [ ] **A205. Should the quota error carry the body's `quota` and `limit` through the transport and the sync error, as the brief asks?** — built (task app-sync/42 · crates/vault-core/src/sync/http.rs (error_of), crates/vault-core/src/sync/client.rs (SyncError::Quota))
  A new variant breaks code outside this task's paths. The R-3.6.169 wording only needs to know it is a quota refusal.
  - [x] Carry only the code (`Server { 403, "quota_exceeded" }` becomes `SyncError::Quota`); the wording names no number _(recommended, built)_
  - [ ] Add `TransportError::QuotaExceeded { quota, limit }` and `SyncError::Quota { quota, limit }`, which means editing vault-cli (its exhaustive `transport_failure` match) and the places in vault-mcp and vault-wasm that build `Server { status, code }` directly
  - [ ] Other:

- [ ] **A206. After a quota refusal, should the 5-minute runner round keep trying?** — built (task app-sync/42 · crates/vault-core/src/sync/client.rs (SyncError::is_retried), docs/SPEC.md R-3.4.26)
  The spec says any other refusal is not retried on the interval. The copy was written so it does not promise an automatic sync.
  - [x] No: wait for the next edit, server event or Sync now, as other refusals do (R-3.4.26) _(recommended, built)_
  - [ ] Yes: keep the interval round, so space freed elsewhere is picked up within 5 minutes, at the cost of uploading the refused file again each time
  - [ ] Other:

- [ ] **A207. What does the vault's sync line say for a round past the storage quota?** — built (task app-sync/42 · app/src/i18n/locales/*.json `sync.errorQuota`, app/src/shell/settings/VaultSync.tsx)
  R-3.6.169 says it is said as that limit of the account, never as access lost or as a refusal to try again later.
  - [x] en-US: "Your account is at the storage limit this server sets, so your edits weren't uploaded. They're kept on this device until there's space again." (written per market in all 12 catalogues) _(recommended, built)_
  - [ ] Also name the limit in bytes, which needs the body's `limit` carried through (see the first assumption)
  - [ ] Other:

- [ ] **A208. Does a link's first-sync check stay on after a quota refusal?** — built (task app-sync/42 · crates/vault-core/src/sync/client.rs (locked_round))
  Read-only ends the link because that refusal never goes away. A quota does go away, so ending the check is not needed.
  - [x] Yes: the quota passes once space is freed, so the link's check carries on in the next round _(recommended, built)_
  - [ ] End it, as a read-only refusal does
  - [ ] Other:

- [ ] **A209. sync.errorQuota tells a member of a shared vault that *their* account is full, but the storage quota is the vault owner's** — built (app/src/i18n/locales/en-US.json:1739)
  Review (behaviour): How Settings → Vaults and the popover should word a sync round past the storage quota when the reader may be a member of someone else's vault, not its owner. The status does not carry the vault's role.
  - [x] One neutral wording that names the account that owns the vault ("The account that owns this vault is at the storage limit this server sets…"), in all 12 locales _(recommended, built)_
  - [ ] Separate owner and member wordings, picked by the vault's role
  - [ ] Keep "Your account is at the storage limit"
  - [ ] Other:
  <!-- review: {"file": "app/src/i18n/locales/en-US.json", "lens": "behaviour", "title": "sync.errorQuota tells a member of a shared vault that *their* account is full, but the storage quota is the vault owner's", "unit": "app-ui-core"} -->

- [ ] **A210. A sign-out that told the server and forgot the sign-in still fails when one agent token can't be forgotten, and the retry then says 'server not told'** — built (crates/vault-core/src/sync/account/mod.rs:314)
  Review (behaviour): What a sign-out should report when the server was told and the sign-in was forgotten, but an agent token's secret or entry can't then be forgotten on this computer.
  - [x] Report the sign-out as told (Ok(true)), log a warning, and forget the leftover agent token at the next sign-out _(recommended, built)_
  - [ ] Report the sign-out as failed (the old behaviour; a retry then wrongly says the server wasn't told)
  - [ ] Add a separate outcome for the leftover agent tokens
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/account/mod.rs", "lens": "behaviour", "title": "A sign-out that told the server and forgot the sign-in still fails when one agent token can't be forgotten, and the retry then says 'server not told'", "unit": "vault-core-sync"} -->

- [ ] **A211. How does the CLI report a certificate that the check refuses?** — built (task app-sync/37 · crates/vault-cli/src/remote.rs (certificate_failure, certificate_message, watch_failure_line); docs/SPEC.md R-3.3.62)
  R-3.3.62 says such a certificate is refused, naming both fingerprints, but not the exit code or the wording. An untrusted certificate already exited 6 before this change.
  - [x] Exit 6 with CertificateProblem::describe(); for a self-signed or changed certificate it adds that the CLI accepts no certificate itself and that you compare the fingerprint and accept it when signing in to the server in the desktop app _(recommended, built)_
  - [ ] Exit 1, as for a server that refused the request
  - [ ] The bare transport error, as before
  - [ ] Other:

- [ ] **A212. Should the CLI keep following redirects from a sync server now that it uses the app's check?** — built (task app-sync/37 · crates/vault-cli/src/remote.rs server_client; docs/SPEC.md R-3.3.62)
  The app follows no redirects (R-3.4.33), and the spec says the app is stricter than the CLI. Dropping redirects would be a CLI change nobody asked for. A redirect to another host still meets the pin check.
  - [x] Yes: reqwest's default redirects as before, but https-only for an https:// server (never from https to http) _(recommended, built)_
  - [ ] No redirects, exactly like the app's client
  - [ ] Other:

- [ ] **A213. Does the login's domain or email lookup also honour pins?** — built (task app-sync/37 · crates/vault-cli/src/find.rs (unchanged))
  R-3.8.22 has the app's discovery trust the OS only. Once found, the server's own requests do honour its pin.
  - [x] No: OS trust only, as in the app (no pin is ever kept for a domain) _(recommended, built)_
  - [ ] Yes: use the pin of the server the lookup finds
  - [ ] Other:

- [ ] **A214. Should the OS verifier's error-level log of each refused certificate be suppressed?** — built (task app-sync/37 · crates/vault-cli/src/main.rs subscriber; crates/vault-core/src/sync/account/tls.rs is_refusal_log)
  E9 says expected outcomes are never logged as errors. The new end-to-end test failed on this log.
  - [x] Yes: the CLI's subscriber drops rustls_platform_verifier error-level events and keeps its warnings _(recommended, built)_
  - [ ] No: leave it, and accept an error log for an expected outcome
  - [ ] Other:

- [ ] **A215. Is every agent whose own unpushed work a merge took in named as a co-author, or only agents whose sign-in is currently refused (held)?** — built (task app-sync/38 · crates/vault-core/src/sync/client.rs (merge) and crates/vault-core/src/sync/attribution.rs (note_merged, merged_agent); docs/SPEC.md R-3.9.14 (marked assumed 2026-12-25))
  The client cannot know at pull time which agents are held: that is learnt only when a push is refused, and the round pulls before it pushes. A vouched agent whose edit is merged before its push has the same problem of its text going out as the device's.
  - [x] Every agent whose own unpushed work alone made up the local side of the merge, held or not (built) _(recommended, built)_
  - [ ] Only agents held at that moment because their own token was refused
  - [ ] Other:

- [ ] **A216. Is the agent still named when a person also edited the file before the merge?** — built (task app-sync/38 · crates/vault-core/src/sync/attribution.rs merged_agent (uses agents_of))
  Without a merge, a file both a person and an agent changed already goes out as the device's with no agent named; it was never held back. Naming the agent only after a merge would be inconsistent with that.
  - [x] No: only when the local side was that one agent's work alone, as R-3.4.27 already decides (built) _(recommended, built)_
  - [ ] Yes: name any agent whose writes are among the local edits
  - [ ] Other:

- [ ] **A217. Does the retry that drops co-authors no longer in the vault keep the agent co-author?** — built (task app-sync/38 · crates/vault-core/src/sync/client.rs push_credited)
  The spec's last-resort retry goes "without the co-authors" so a device is never blocked; keeping the agent there could keep an older server refusing the push.
  - [x] Yes for the retry that keeps the members still listed (an agent is not a member); the last retry, without any co-authors, drops it too, as R-3.9.14 says (built) _(recommended, built)_
  - [ ] Keep the agent even on the last retry without co-authors
  - [ ] Other:

- [ ] **A218. How is the storage limit worded on the Server page?** — built (task app-sync/41 · app/src/shell/settings/ServerPanel.tsx (server.limit.storage in app/src/i18n/locales/*.json))
  R-3.6.175 says the page names the storage limit but doesn't give the wording or the units; formatSize is what attachments already use.
  - [x] "Each account can store up to {size}." with the app's byte units (formatSize: KB/MB/GB in the locale's number format, base 1024) _(recommended, built)_
  - [ ] Exact bytes
  - [ ] Decimal units (GB = 10^9)
  - [ ] Other:

- [ ] **A219. What does the page show when a server's /info doesn't mention storage_per_account (a server older than the storage quota)?** — built (task app-sync/41 · crates/vault-core/src/sync/account/hosting.rs Limits; app/src/core/hosting.ts decodeServerInfo)
  R-3.8.20 now lists storage_per_account, but older servers don't send it; refusing their whole info would hide the rest of the page.
  - [x] No storage limit, nothing shown (serde default None in vault-core, null in decodeServerInfo) _(recommended, built)_
  - [ ] Treat the answer as malformed and show none of the server's info
  - [ ] Other:

- [ ] **A220. What does the desktop Server page do if the shell's page lacks userId or an account's operator/disabled flag?** — built (task app-sync/41 · app/src/platform/accounts.ts decodeServerPage)
  The shell built with this task always sends them, so a missing one is a bug at the boundary.
  - [x] Reject it as a malformed shell reply (internal, reported) _(recommended, built)_
  - [ ] Accept it and hide the controls, as before
  - [ ] Other:

- [ ] **A221. A storage limit above 2^53 bytes makes the app treat the server's whole GET /info as unreadable** — built (app/src/core/hosting.ts:75)
  Review (behaviour): Should a `[hosted] storage_per_account` above 2^53-1 bytes (about 9 PB) be refused by the server's config, or accepted with the app tolerating or clamping it? I built the server-side refusal. It goes in crates/allmend-server/src/config.rs as STORAGE_PER_ACCOUNT_MAX, with the regression test a_storage_quota_above_what_the_apps_read_is_refused. That keeps the app's existing test, which expects 2**60 in GET /info to be rejected, and both sides now agree. The cap is not written into docs/SPEC.md as settled.
  - [x] Server refuses a value above 2^53-1 at start (built) _(recommended, built)_
  - [ ] App accepts any finite positive storage limit and shows it
  - [ ] App treats an unsafe value as 'no limit shown'
  - [ ] Other:
  <!-- review: {"file": "app/src/core/hosting.ts", "lens": "behaviour", "title": "A storage limit above 2^53 bytes makes the app treat the server's whole GET /info as unreadable", "unit": "app-ui-core"} -->

- [ ] **A223. Which MCP error code does a claim or release refused because of the server's certificate get?** — built (task app-sync/44 · crates/vault-mcp/src/service.rs (unconfirmed); docs/SPEC.md R-3.3.62 and R-3.4.30; docs/spec/03-agents-mcp-cli.md claim_task row)
  The spec said only that an unreachable server is `offline` ("can't claim while offline"). A refused certificate never fixes itself by retrying later, and a new code would change the tools' contract. The CLI's exit code stays 6 either way.
  - [x] `sync_error`, with the CLI's wording of the certificate problem (built) _(recommended, built)_
  - [ ] `offline`, as before, with the certificate wording in the message
  - [ ] A new code, e.g. `certificate`, added to the tools' error codes (R-3.3.40)
  - [ ] Other:

- [ ] **A224. What does the MCP's message say around the CLI's certificate wording?** — built (task app-sync/44 · crates/vault-mcp/src/service.rs (unconfirmed))
  The CLI's wording includes "the CLI accepts no certificate itself ... accept it when signing in to the server in the desktop app", which is also right for an agent running under `allmend mcp`. The framing keeps the "nothing was claimed or released" ending that the other claim errors use.
  - [x] "the vault's sync server was not trusted: <CLI wording>; nothing was claimed or released" (built) _(recommended, built)_
  - [ ] Only the CLI's wording, with no MCP framing
  - [ ] Other:

- [ ] **A225. How should the web accounts UI word a Link or Open whose first round fails with the quota code?** — built (task app-sync/43 · app/src/core/webSync.ts failureOf)
  A link's quota refusal comes after its reads reached the server, so the vault is usually linked and the quota shows in the status. This mapping is a safeguard, and it follows R-3.6.169: never read-only or access lost.
  - [x] As the server's quota refusal (code `refused`, field `quota`, serverCode `quota_exceeded`, so `accounts.error.quota`), as the desktop shell's Upload refusal _(recommended, built)_
  - [ ] As read-only (`refused` without a field)
  - [ ] As a generic failure (`internal`)
  - [ ] Other:

- [ ] **A226. Should the merge's agent credit follow a rename that history did not record, such as an outside `mv` of the changed file (which the scan sees as a delete plus a new file)?** — built (task app-sync/46 · docs/SPEC.md R-3.4.21 (marked assumed 2026-12-25, not confirmed); crates/vault-core/src/sync/attribution.rs follow_renames)
  R-3.3.79's lineage and R-3.4.27's attribution both go by history's records, so the credit does the same. A merged file's content differs from its base, so the scan never lists its rename as a rename op.
  - [x] No. Only renames history recorded (made through the app, CLI or MCP) are followed. After an outside mv the old path's note goes with its delete, and the file at the new path goes out as the device's alone. _(recommended, built)_
  - [ ] Yes. Infer the rename from the note id or the content and move the credit there too.
  - [ ] Other:

- [ ] **A227. When a binary clash keeps the agent's local version as the conflict copy, should the copy's record in this device's history name the agent too?** — built (task app-sync/46 · crates/vault-core/src/sync/client.rs merge (BinaryMerge::Conflict); docs/SPEC.md R-3.9.14)
  R-3.9.14 already credits whichever file keeps the agent's version when it is pushed. The brief only named write_merge.
  - [x] Yes. The copy's local record names the agent as co-author, matching what the push does. _(recommended, built)_
  - [ ] No. Only the text merge's record names the agent.
  - [ ] Other:

## Settled

- A5. Task app-sync/02 has to write the callout's local text into the sync merge's history record, but the code that builds that record is outside the task's owns. Can the task also own crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs, or should it be built without the record for now? → (a, recommended) Add crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs to the task's owns. In client.rs, `let note = MergeNote { resolutions: …, dropped_duplicates: … }` (about line 1278) becomes `let note = MergeNote::of(&merged);`. vault/tests.rs::losing_due gets `..MergeNote::default()`. Task 01 is built, and no other building task owns either file now. (changed from what was built) (agent, 2026-12-22) → docs/decisions/2026-12-22-task-app-sync-02-also-owns-the-sync-client-s-merge-record-ca.md (task app-sync/02)
- A137. The task can't be built inside the paths it owns. Should its `owns` be widened to cover the code that records, writes and shows a session's co-authors, or should the work be split into a second task that owns those paths? → Widen the task's owns to also cover crates/vault-core/src/vault, crates/vault-core/src/session, app/src/shell/editor and app/src/i18n/locales (recommended). The design I would build: ChangeRecord gets `coauthors: Vec<Actor>` and `session: Option<String>`, both left out when empty, kept by compaction, and covered by the round-trip proptest. The push body and the wire Change get optional `coauthors` and `session`. The server only accepts co-authors who are `user:` members of the vault, with a cross-vault isolation test. The client groups pushes by (actor, co-authors, session). Received records keep both fields. ChangeEntry carries both. The editor passes the session's participants and its id to the writer's saves. Changes groups a session's records under 'ana and sam' and undoes exactly those records through the existing undoChanges. (changed from what was built) (agent, 2026-12-23) → docs/decisions/2026-12-23-task-app-sync-22-also-owns-the-vault-and-session-history-wri.md (task app-sync/22)
- A115. Should the desktop app take part in live co-editing (presence and sessions)? → Desktop joins too, which needs its Tauri shell to carry the live stream and the relay (agent, 2026-12-23) → docs/decisions/2026-12-23-the-desktop-app-joins-live-co-editing-as-the-proposal-says-a.md (task app-sync/15)
- A1. Does the 5-minute interval round also run after a failure a retry cannot mend (signed out 401, access lost 403/404, protocol error)? → No: the interval round stands down until the next edit, server event or sync_now (focus/wake), as R-3.4.26 already says for such failures (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/01)
- A2. What does the runner report for a round skipped because another client of the folder holds the sync lock? → Nothing on rounds(): the status stays as it was and the round is retried after the backoff (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/01)
- A3. Which storages grant the sync lock without one of their own? → Server store and browser storage grant it by the Fs trait's default (the browser's tabs get a Web Lock in step 9); MemoryFs holds it in process; NativeFs uses a kernel lock (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/01)
- A4. A push refused with 403 (a viewer's local edit) now shows "Access lost", which says the vault was removed or unshared → Option 2: map Forbidden to AccessLost only when a read request is refused. Treat a 403 on push after the round's pull succeeded as an Error that says the vault is read-only for this account or token, with a test for a viewer that has a local edit. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A6. Signing in again to a server this computer is already signed in to: what happens to the earlier sign-in? → Replace it, and revoke the earlier token on the server, so no device is left behind (one account per server per device, §Q9) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/03)
- A7. Sign-out while the server can't be reached: what happens? → Forget the token here anyway and report serverTold=false; the device stays in the account's list until it is revoked from another device (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/03)
- A8. Once a self-signed certificate is pinned for a server, what if that server later shows a certificate the OS trusts? → It warns as 'changed' with both fingerprints, like any other certificate (the pin is the only certificate that server is trusted with) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/03)
- A9. Revoke on this computer's own row in the device list: what happens? → It signs out, exactly as Sign out does (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/03)
- A11. Sign-out with a locked keychain reports success and 'server told' while the token stays in the keychain and valid on the server → Fail with `io` (KeychainUnavailable) and keep the sign-in until the keychain answers (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A12. A token the server issued is neither kept nor revoked when keeping it fails → Revoke the new token, and the earlier one if this computer no longer holds it (no device left behind) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A13. How do signed out and access lost travel to the UI? → As state offline with pending and reason signedOut|accessLost (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/04)
- A14. Which server gets an internal client error from the desktop app? → The server of the first open vault on a server this computer is signed in to, else the local log (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/04)
- A16. How is a wake of the computer detected? → A 15 s timer tick whose wall clock moved more than 30 s further than it waited (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/04)
- A17. Which trace does the event stream use? → A fresh trace of its own per stream (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/04)
- A18. What happens to an Open from server whose download succeeded but whose mount failed? → The downloaded vault stays in the folder; only a failure before or during the first sync removes the .allmend it made (and only if that is all the folder holds) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/04)
- A19. Is the two-replica smoke run a test in the database test harness, or a `deploy/smoke.sh` run of the image under docker compose? → A case in crates/allmend-server/tests/db (real Postgres and SeaweedFS, two in-process replicas behind a round-robin TCP proxy that passes over a down replica, one replica stopped and restarted mid-run) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/13)
- A20. How long is a remote MCP session kept in the database for other replicas to take over? → 7 days after it was made or last taken over, then 404 and the client starts a new session (MCP_SESSION_KEEP_SECS) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/13)
- A21. Should the server copy's MCP history (`.allmend/local/`) also live in the database on SQLite, a single process? → Yes, one code path for both: remote MCP undo and claim holds now survive a server restart (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/13)
- A22. E9: a client error's free-text `detail` (possibly note paths or content) goes into the server operator's error log → Option 2: the error-level line carries only the bounded identifiers and the trace id, and `detail` is logged at debug level. This is the more restrictive option, it can be loosened later, and the trace id still links the report to the app's local log, which keeps the full detail. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A23. The client_errors metric uses the client-chosen `code` as a label, so any signed-in device can create unbounded metric series → Label only the known codes and map anything else to `other`. Keep the exact code in the one error log line, and update R-3.8.18 to name the set. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A24. A file that both a local agent and the person (or a second agent, or an outside program) changed since it last synced: whose change is it on the server? → The person's, pushed as the device's own (built): the device vouches only for what is the agent's alone (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/14)
- A25. How does a change record who vouched for an agent? → Through the change's existing `device` field: an `agent:` change with a device was vouched for by that device, and the server knows its user (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/14)
- A26. Under which spelling is an agent's push recorded when its writes used different letter cases (agent:claude, then agent:Claude)? → The newest write's spelling (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/14)
- A27. A file that existed before the agent changed it but has never synced (a new vault's starter files): whose change is its first push? → The person's (built): its first version was not the agent's (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/14)
- A28. What should Keep both do with a task-title conflict? → Write the remote title as a description line under the task (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/02)
- A29. Should conflicts written when a save from the app is merged onto a newer version of the note (R-3.10.6, replay) also keep their local text in history? → No record for now, so Keep theirs is off for their text conflicts (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/02)
- A30. Should Conflict's new fields be required in the app's types? → Optional in types.ts until the shell's demo data carries them (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/02)
- A31. What should Keep both do for a conflict copy of a binary file? → Refuse it as invalid: the card offers Keep this version and Delete the copy (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/02)
- A32. What should be shown for who, when and the local text when history has no record of the merge? → The note's last change for who and when, and the lines right above the callout up to a blank line as the local text (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/02)
- A33. Keep mine and Keep theirs leave the blank line the merge added after the callout, so a paragraph becomes two paragraphs → Record in the merge record whether a separator was added, and remove it on Keep mine or Keep theirs while the record matches (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A34. On a conflict copy's card, what does Keep this version keep? → The copy's content, which replaces the file; Delete the copy keeps the file as it is (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/05)
- A35. Should Sign out in the desktop app ask first when the server's vaults have edits waiting? → No: the files and the waiting edits stay, so it signs out at once (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/05)
- A36. Does Disconnect ask first? → Yes: a dialog says every file stays and the server vault is untouched (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/05)
- A37. Is the sidebar's sync indicator a button whose popover lists every open vault, those on this device only too? → Yes, whenever the vaults are known: the status element stays the same as states change (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/05)
- A39. On a conflict copy's card, what does Keep this version keep? → The copy's content, which replaces the file; Delete the copy keeps the file as it is (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/05)
- A40. Should Sign out in the desktop app ask first when the server's vaults have edits waiting? → No: the files and waiting edits stay and are sent after the next sign-in, so it signs out at once (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/05)
- A41. Does Disconnect ask first? → Yes: a dialog says every file stays and the server vault is untouched (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/05)
- A42. Is the sidebar's sync indicator a button whose popover lists every open vault, including those on this device only? → Yes, whenever the vaults are known, so its status element stays the same as states change (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/05)
- A44. How is a claim refused while offline or signed out? → As `unavailable` with field `server` (other unconfirmed outcomes: field `sync`), worded in the app (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/06)
- A45. What do the claim refusals say? → "You can't take or release this task while offline: the sync server has to confirm it first. Nothing was changed." / "The sync server didn't confirm this, so nothing was changed. Try again in a moment." / an unconfirmable-claim text (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/06)
- A46. Does `assign:me` typed into a view's or query block's text mean the account's handle in a synced vault? → No: only the task list's "Me" filter asks for the handle; `assign:me` in text still matches nobody (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/06)
- A47. How are other people named in Changes? → By their member handle; another person's device is shown as that person, because the server records pushes as user:<id> (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/06)
- A48. When the open vaults have different handles, what does the "Me" filter do? → It isn't offered (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/06)
- A49. When are the people's names loaded again? → When the vault opens, and each time its sync status turns synced (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/06)
- A50. "Take this" on a task without an @id can claim a different task once the server's version is pulled → Compare the task's title (the line without its tokens). An inserted or renamed task is refused as a conflict ('changed somewhere else, try again'). Another device's claim of the same task is refused naming who holds it. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A51. After switching accounts on the same server, claims assign the previous account's handle → Drop the kept handle only when a different account is signed in than the one it was saved for. While signed out, the kept handle still shows, which is display only, since a claim needs the server. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A52. How does the web app know a server serves it, so it offers Accounts and sync? → GET /healthz answers {"status":"ok"}; when nothing answers, go by whether it did on an earlier visit in this browser (localStorage) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/07)
- A53. What device name does a browser sign in as when the user gives none? → The browser and the system from the user agent, in English ("Firefox on Linux") (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/07)
- A54. Open from server on the web (§Q25): how does the user reach a server vault? → The existing Open from server dialog lists the account's server vaults; choosing one downloads it into the browser's storage with no folder picked (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/07)
- A55. Does a server vault opened in the browser open again on the next visit, and what happens to its files when it is closed? → It reopens on every visit until closed; closing keeps its files in the browser's storage, and opening it again later catches up from there (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/07)
- A56. Should a web build that no server serves still say "Connecting to a sync server comes in a later version"? → Keep the existing sentence for a web build no server serves (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/07)
- A57. Signing out when the server answers 401 (this browser is already signed out there): is that reported as "the server was told"? → Yes: the server has no sign-in left to end, so no "stays in your account's list" warning (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/07)
- A58. Signing out while the server is out of reach leaves the HttpOnly cookie, so the browser is signed in again on the next load → Keep a pending-logout flag in localStorage. While it is set the browser is signed out and uses the cookie for nothing. POST /auth/logout is sent first on the next start (session ask) or sign-in. The note reads: 'told the next time the app opens here and can reach it' (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A59. A picked folder linked by the desktop to another server is synced against this page's server with the other server's vault id → Show the vault's own state: offline, signed out of that server, with its edits waiting. Send no request (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A60. A 5xx from /healthz while the server is down counts as "no server" and erases the remembered flag, so server vaults vanish during an outage → Fall back on a 5xx, 408, 429 or no answer. Treat a 2xx without the server's body, or a 404, as not served (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A61. App start waits on the /healthz probe, with no timeout, before anything else loads → 3 s, run alongside the storage check (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A62. Open from server now wipes a disconnected server vault's folder, losing its local edits → Open the folder as it is: a local vault that keeps its notes and does not sync until the user links it (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A63. Does the self-hosted compose stack serve the web app at / by default? → Yes: the image ships the web build and compose.yml and the example config set [web] dir to it (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/08)
- A65. What does Notes in the bottom bar do? → Opens the drawer on its Notes tab (notes tree, Recent, bookmarks) and is marked current while a note is shown (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/09)
- A66. How does a phone open on Today when tabs from an earlier visit are kept? → Today is shown in the tab that was showing; the other kept tabs stay for a wider window (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/09)
- A67. What does swiping right on a task that is already done do? → Nothing: only an open task completes (a done row doesn't slide right) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/09)
- A68. Which day is "Next week" in the Reschedule choices? → The first day of next week, by the vault's week start (as quick capture reads "next week") (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/09)
- A69. Do the phone and tablet Playwright profiles get their own projects? → No: they are journeys in the existing web-chromium and web-webkit projects, run with touch on, so `make app-e2e-web` runs them unchanged (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/09)
- A71. Do a vault's open invites count towards its member quota? → Yes: members plus open, unexpired invites are counted when an invite is made; an accept counts members only (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/11)
- A72. How is a passed quota answered? → 403 quota_exceeded, with quota and limit in the problem body; the web app words it as a limit of the account (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/11)
- A74. What form does the invite link take? → <public_url>/#/settings?invite=<token>: opens the server's web app on Settings, token in the fragment (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/11)
- A75. Is the hosted door shown while no hosted service runs? → No: CLOUD in app/src/product.ts is null, so the sign-in asks for an address straight away; setting it shows the two doors (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/11)
- A76. After joining by invite on the web, is the vault opened straight away? → No: the dialog names the vault and points to Open from server under Vaults (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/11)
- A77. Where does the desktop app accept invites and look up a server from an email or domain? → Not yet: the desktop takes an invite link's server in the address field, and the invite is accepted in the web app; discovery waits for a shell command (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/11)
- A78. An invited person with no account on an invite-only server can't join: the Join dialog says to sign in, and the sign-in now hides Create account → (a): an invite token is the newcomer's permission to create an account with the invited address. Show Create account in the sign-in reached from the Join dialog and pass the token to signup. Record it in R-3.6.174 and R-3.8.2 as assumed. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A79. After signing in on the desktop with a pasted invite link, the token is dropped without a word, so the user thinks they joined → (b): when parseInviteLink matched the address, show a short note after sign-in that the vault is joined by opening the invite link in a browser. Mark it assumed in R-3.6.173. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A82. Who may export a vault with its history? → Any member who can read it (an export holds nothing a pull doesn't) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/12)
- A83. How are imported changes attributed when they name another person or device of the importing server? → Recorded as moved-<id>; the importer's own ids and ids this server doesn't know are kept; agents keep their names (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/12)
- A84. What happens when the archive lacks old versions that clean-up (GC) removed on the source server? → The history before them becomes opening revisions by the importer; the import is refused only when a file's current content is missing (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/12)
- A85. Where is the Server page available? → Only in the web app for now; the desktop app needs shell commands in app/src-tauri, which is outside this task (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/12)
- A86. Is an imported vault opened straight away? → No: the page says to open it from Open from server… under Vaults (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/12)
- A87. Does the smoke run move the vault between two servers? → No: one server, export then import as a new vault, comparing the history and files byte for byte (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/12)
- A88. server.error.incomplete takes a pre-joined file list with no count, so fi reads plural for one file and every locale gets an English ", " list → The first five named, the rest counted ('a, b, c, d, e and 35 others'), in the locale's list form (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A89. An import keeps every change line in memory with no overall bound, so one signed-in account can exhaust the server's memory → Keep the import's memory bounded. Either spill the parsed changes to a temporary file and stream them back for planning and commit, or add an operator setting that caps the bytes or changes one import may hold (and refuse with 413 or 422 past it), and limit how many imports run at once. Refuse a change line as soon as the count goes past `header.head`. Write the cap into R-3.8.24 alongside "no size limit but a line's". (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A90. An import cancelled mid-request (client disconnect, proxy timeout, shutdown) leaves its store vault behind with no account record → Run the import in a task detached from the request (tokio::spawn and await its JoinHandle), so a dropped request cannot cancel it before its own cleanup. Alternatively, guard the store vault with a drop guard that spawns the purge. Add a test that drops the request mid-import and asserts `store_vault_ids()` is unchanged. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A91. An import stopped part-way (process stop, restart or dropped request) leaves a store vault with every uploaded blob, and GC never removes it → An hour without a touch (the import touches its row at most once a minute while it makes progress) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A92. Any signed-in person can exhaust server memory: an import holds every change of an unbounded body in memory → [sync] max_import_history_bytes = 128 MiB of change lines (413 payload_too_large beyond), a change past the header's head or with more than 1000 ops refused at its line, and 2 imports per process (the rest wait) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A93. How often does a sync round refresh the device's members cache, and what does Settings' "Members as of {time}" mean? → Fetch the list when the cache is a minute old or more (or missing, unreadable or dated in the future), and write `as_of` on every fetch, so the time is when the server last confirmed the list (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/18)
- A94. How quickly does the app ask the server for names again after changes come into a vault? → At once if the vault was last asked 10 s ago or more, else once at the end of those 10 s (at most six asks a minute per vault) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/18)
- A95. Where should the coverage run build its instrumented test programs? → Its own folder, target/coverage (set and exported in scripts/coverage.sh before cargo llvm-cov show-env) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/19)
- A96. How should the next unexplained allmend-server start failure be recorded? → A report file per failure in target/allmend-server-failures/, named in the panic (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/19)
- A97. When does the desktop sign-in look up the server for an email address or a domain? → When Sign in or Create account is pressed; the field then shows the server's address and the sign-in goes on in one step (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/20)
- A98. What does the address field's hint say now that it also takes an email or a domain? → New hint text in all twelve catalogues naming email and domain too (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/20)
- A99. After signing in on the desktop with a pasted invite link, is the invite accepted at once? → The Join a shared vault dialog opens and the user presses Join vault, as on the web (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/20)
- A100. How does the desktop app say that no server was found for a domain? → Reuse invalidAddress ('That isn't a server address. Enter one like https://…'); an unreachable domain uses unavailable; a domain certificate the system refuses uses certificate, with nothing to accept (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/20)
- A101. Does a desktop export say anything once saved, or when the save dialog is cancelled? → Nothing in either case, as with a browser download (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/20)
- A102. How long may a desktop import take before it is given up? → One hour from the first byte sent to the server's answer (IMPORT_TIMEOUT); exports have no total limit, only a 30-second wait per read (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/20)
- A103. Does the self-hosted compose stack serve the web app at / by default? → Yes: deploy/compose.yml sets `[web] dir` to the image's web build (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/08)
- A105. When does the web app ask the browser to keep its storage (navigator.storage.persist())? → At every start, once the page has loaded, in a browser that keeps files, unless the storage is persistent already (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/10)
- A106. Does the web app show an Install prompt of its own? → No: people use the browser's own Install / Add to Home Screen, and the Tailscale guide says where to find it (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/10)
- A107. When does a new version of the web app take over? → Once no page of the app is open (no skipWaiting); an open page keeps the code it started with (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/10)
- A108. Which files does the service worker keep? → Every file of the build except source maps (about 20 MB), downloaded once per version after the page has loaded (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/10)
- A109. Where does Settings say that the app won't open offline (§3.11 'Settings says so')? → Settings → Vaults, under Open from server…, shown only when the worker couldn't be registered (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/10)
- A114. Which colours does the manifest and the page's theme-color use? → The default scheme's (Meadow) background: light #f8faf9, dark #131c18 by system mode (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/10)
- A116. How should a session's writes be attributed (§Q16 (a): co-authors, and undo of the session as a whole in Changes)? → The writer is recorded alone (as §Q16 (b)) until history has a co-author field (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/15)
- A117. Is sharing one's presence on or off by default? → On by default, kept per browser, switched in Settings → Accounts (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/15)
- A118. What happens when the same note is open in two panes of one page, and which note is the page's presence? → One participant per page per vault: the active pane's note; two panes of the same note start no session (they already share one document) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/15)
- A119. How often does the writer write the session's text? → At most 2 s after a change, and when the session ends (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/15)
- A120. Where does a line added from outside go when the session typed at the same spot? → Before the session's typing, so lines from outside stay whole (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/15)
- A121. During a session the line under the title leaves out viewers who also have the note open → 'Editing live with ana; bo also has it open': participants, then viewers (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A122. A live stream that falls behind loses relay messages and presence changes and says only `resync`, which the live client ignores → Send a fresh `presence` after `resync` on a live stream, and state in R-3.9.16 that a `resync` on a live stream means relays may have been lost, so the client restarts its session sync. Move live announcements to their own channel so plain streams no longer lag because of typing bursts. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A123. Should the app-sync proposal's status be set to `built` now? → Keep `building` until task app-sync/17 (per-agent tokens from Connect) is done, and say why in "Built" (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/16)
- A124. Which answer to §Q14 do the spec and decisions cite? → (a): the owner's answer of 2026-12-01 ("I agree to all"), built as its own step after the others; R-3.6.176 and the 2026-12-22 live co-editing decision corrected to say so (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/16)
- A125. Where do the "(verify)" points that could not be checked here go? → Leave them as the existing open assumptions A111 (iOS Safari), A112 (service worker behind an untrusted certificate) and A113 (tailscale serve), and list them in the proposal's "Built"; add no new item, because a builder may not run `discipline assumptions add` (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/16)
- A126. Who runs the real-phone check, and what does it cover? → The release's owner runs it before any release that changes the phone layout: the web app opened from the home screen on an iPhone and an Android phone, the bottom bar, a swipe each way, capture and one sync round, with the result in the release notes (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/16)
- A128. When Revoke is pressed in Settings → Agents on a token this computer keeps, should the computer keep the token or forget it? → Keep it, marked refused, so the agent's changes wait. 'Stop using' revokes the token and forgets it, after which the device vouches for the agent again (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/17)
- A129. An agent already has a token on a server and is connected for a second vault on that server, or with different access. What happens to its token? → One token per agent per server: the old token is revoked and a new one is created covering both vaults, with the access chosen last (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/17)
- A131. What about an agent whose name cannot be a token name (more than 64 characters, or characters other than A-Z a-z 0-9 . - _)? → It gets no token and the device keeps vouching for it. In Connect the checkbox is disabled and says why (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/17)
- A132. Where is renewing a refused agent token done? → By connecting the agent again in Connect with 'its own sign-in' ticked. Settings → Agents offers Revoke and Stop using (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/17)
- A133. An agent token issued in Connect stays kept and in use after the user unticks the option or cancels the dialog → Option 2: a token this dialog issued is forgotten (forgetAgentToken) when the user unticks the box and submits again, or closes the dialog before connecting. The visible state then matches what the sync uses. Record the answer in R-3.4.36 and R-3.6.78. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A135. When is 'An agent in the cloud' offered, and how many addresses does it show? → Once any open folder vault syncs: one choice after 'Another agent', listing one address per server, since the consent page picks the vaults (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/21)
- A136. Which address is shown: the server's public URL or the address this computer syncs with? → GET /info's public URL + /mcp, falling back to the sync address when the server doesn't answer (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/21)
- A138. When a round holds back a refused agent's changes and pushes the rest, should the round end as failed (with the agent's refusal) or as synced with the held agent reported? → The round fails with the agent's refusal after pushing everything else, so the app shows agentSignIn and allmend sync exits 1, as before (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/24)
- A139. What should the MCP call a claim refused because the agent's own sign-in was refused, and how should it word it? → A new code `agent_sign_in` with one message covering both causes (the server refused the sign-in, or the keychain couldn't be read): renew it in the app's Connect, or unlock the keychain. The CLI exits 1 (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/24)
- A140. While an agent's changes are held back, every round throws away its report, so too-large files, skipped files and merged conflicts are never reported → Keep the error, keep the round's partial report on the client (held_report), and have the app and the CLI show its files left out and its counts before the error (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A141. When `allmend login` is given an email address and no `--email` or `ALLMEND_EMAIL`, is that address the account's email? → Yes: the email address given is the account's email; a bare domain still needs `--email` (exit 2) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/25)
- A142. What does `allmend login` do when a domain's /.well-known/allmend names a server over plain http on another computer? → Refuse it (exit 1) before any password is sent, as the desktop does (R-3.4.33); a server typed with http:// is still taken as before (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/25)
- A143. What does `allmend login` use GET /info for, and what does it show of the lookup? → Read /info before the password prompt: refuse a server whose sign_in lacks "password" (exit 1); go on when /info is missing or unreachable. Name the server found on stderr ('note: <given> names the server <url> (<name>)'). Stdout and JSON are unchanged (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/25)
- A144. What is the new wording of accounts.serverHint? → 'You can also enter an email address or a domain to find its server, or paste an invite link here.' (and per-market versions in the eleven other catalogues) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/25)
- A146. Which co-authors does a session's write name: everyone since the session started, or only those who typed since the last write? → Everyone whose typing reached the page since the session started (cumulative) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/22)
- A147. Does Undo session run straight away, or open the bulk undo's dry-run dialog first? → Straight away, as a change's own Undo does, with a toast that says how many changes couldn't be undone (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/22)
- A148. Can any member of the vault be named as a co-author, or only members who may write? → Any member, in any role (a member of another vault never) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/22)
- A149. How does the Changes feed show a session's changes? → One group per vault and session, gathered wherever its changes fall among others, headed by the people (the oldest writer first) with an 'Edited live together' badge (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/22)
- A150. What do the new Changes strings say? → 'Edited live together' / 'Undo session' / 'Undo the live session of {people}' / 'Live session undone.' plus partial and nothing-undone toasts, written per market in all 12 catalogues (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/22)
- A151. More than 64 co-authors makes the core refuse every write for the rest of the session → Name the first 64 who typed (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A152. Cancel or unticking keeps a reissued token whose role or scope the dialog widened → Option 2. Cancel and unticking leave the agent's own sign-in as it was before the dialog: remember the earlier token's role and vaults from the listing, and reissue with them on close or untick. A refused token that was renewed can keep the renewal, because that restores access the user granted earlier. Record it as an assumption in R-3.6.78 and change the read-only regression test to expect the viewer role back. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A153. A push naming a co-author who has since left the vault is refused with 422, and the round stops on every later sync, so none of the device's changes reach the server → Option 4: before the push, filter co-authors against the cached member list (learn_members). If the server still refuses with 422 validation_failed, retry once without co-authors (option 2). Add a regression test against MemoryServer with a co-author it treats as a non-member, showing the push still commits and the other batches follow. (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A154. Co-author refusal is handled only by the all-or-nothing retry; the member-list filter from the chosen Option 4 is missing, so co-authors who are still members lose their credit → On a refusal, ask the server's member list, keep only listed co-authors, then fall back to pushing with no co-authors (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A155. When the token listing fails before issuing, a widened token stays after Cancel → Ask the list once more; if it still fails, issue nothing and show the failure (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A156. How does the desktop page reach the live stream, presence and relay, given the device token stays in the shell? → The shell opens the stream with the device's sign-in and forwards presence, relay and resync (and `closed` when the stream ends) to the page as `shell://live` events, keyed by participant. Typed commands handle presence and relay (built). (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/23)
- A157. How quickly does a stream the page closes end on the server? → The page stops hearing it at once. The blocking read ends at the server's next keep-alive, within 15 s. The page announces 'no note open' first, so others see the person leave right away (built). (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/23)
- A158. Where is the 'Show others which note I have open' switch kept on the desktop? → Per computer, in the web view's storage, the same mechanism as per browser on the web (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/23)
- A159. What error does the desktop return when asked to open a live stream for a vault that isn't on a server? → The existing `notConnected` code (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/23)
- A160. The new behaviour on Cancel (stay open, show the failure, close on a second Cancel) is not in the spec → The dialog stays open on the details step and says agent:<name> still has the sign-in chosen there on <server>, to revoke under Server tokens. The next Cancel closes and leaves the token as it is. Changing the option, name or access, or submitting the step again, makes the next Cancel try again (built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md
- A15. Should Upload show 'Uploading N of M files'? → Report batch progress from the round (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/04) (answer task app-sync/26)
- A38. What does Upload show while the first upload runs? → "Uploading N of M files", once the shell sends the round's progress (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/05) (answer task app-sync/27)
- A43. What does Upload show while the first upload runs? → "Uploading N of M files", once the shell sends the round's progress (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/05) (answer task app-sync/28)
- A64. Should the server image ship a third-party notices file for the web app's npm packages (and the server's crates)? → Generate THIRD-PARTY-NOTICES.txt in the image build with cargo-about and app/scripts/notices.ts, as the desktop bundles do (R-3.6.145) (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/08) (answer task app-sync/29)
- A104. Should the server image ship a third-party notices file for the web app's npm packages (and the server's crates)? → Generate and ship THIRD-PARTY-NOTICES in the image, as the desktop bundles do (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/08) (answer task app-sync/30)
- A70. Should the bar's More show a badge when something in the drawer needs attention (waiting decisions, conflicts)? → A dot or count on More (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/09) (answer task app-sync/31)
- A73. Which quotas does [hosted] have? → Also a storage quota per account, which needs size accounting the store doesn't keep today (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/11) (answer task app-sync/32)
- A80. Who is the server's operator? → Other: I think: first account by default, operator role can then be handed over or shared with others (to reduce bus factor) (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/12) (answer task app-sync/33)
- A81. What can the operator do on the Server page? → Also change the sign-up mode and remove or disable accounts from the app (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/12) (answer task app-sync/34)
- A130. Does signing out of a server also forget the agent tokens this computer keeps for it? → Yes: sign-out revokes and forgets them too (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/17) (answer task app-sync/35)
- A134. Should Connect by URL also issue an agent token and show it once to copy, for hosted agents that cannot sign in through OAuth? → Yes: Connect issues a role-scoped token (viewer or editor, for the chosen vault) and shows its secret once to copy, beside the address (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/21) (answer task app-sync/36)
- A10. Should the CLI also honour the certificate pinned by the app? → Yes: the CLI trusts the pinned fingerprint from accounts.json too (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/03) (answer task app-sync/37)
- A145. While a refused agent's changes are held, another device edits the same file and the next pull merges the two under that device's name; the agent's text then goes out as the device's (R-3.9.14: a file someone else also changed is the device's). Should held agent text in a merged file wait too? → Other: Record the agent as a co-author of the merge now that co-authored records exist (task app-sync/22); the merge stays the device's, naming the agent (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/24) (answer task app-sync/38)
- A110. Where does the home-server-on-Tailscale guide live? → Other: Keep it in docs/guides/ and link it from deploy/README.md (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md (task app-sync/10) (answer task app-sync/39)
- A127. What happens when the server refuses a local agent's own token (revoked, ended, or its role may not write)? → Hold only that agent's operations and push everyone else's, never as the device's; the round then fails with the agent's refusal (`agentSignIn` in the app, `allmend sync` exit 1), and an MCP claim is refused as `agent_sign_in`, saying to renew the agent's sign-in in Connect _(built by task app-sync/24 · crates/vault-core/src/sync/client.rs (round); crates/vault-mcp/src/service.rs (unconfirmed); docs/decisions/2026-12-23-a-refused-agent-token-holds-back-only-that-agent-s-changes-i.md)_ (changed from what was built) (product owner, 2026-12-25) → docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md (task app-sync/17) (answer task app-sync/40)
- A202. Can the task's owned paths be widened to the crate manifests and the app's certificate verifier? Honouring the pin in the CLI cannot be built inside crates/vault-cli/src, crates/vault-cli/tests and crates/vault-core/src/sync/account alone. → Widen owns to crates/vault-core/Cargo.toml, app/src-tauri/src/accounts/tls.rs (and its callers in app/src-tauri/src/accounts), app/src-tauri/Cargo.toml and app/src-tauri/tests/fixtures/tls. Then move the verifier into vault-core as sync::account::tls under the `http` feature (rustls, rustls-platform-verifier and rustls-webpki are already in the lockfile at the same versions). The app and the CLI would both build their clients from it, the CLI passing the pin from AccountStore. The CLI tests would use shared TLS fixtures (vault-cli dev-deps in crates/vault-cli/Cargo.toml would also be needed for a TLS test server). (changed from what was built) (agent (main session), 2026-12-25) → docs/decisions/2026-12-25-tasks-app-sync-37-38-and-41-own-the-files-their-builds-need-.md (task app-sync/37)
- A203. Can task app-sync/38's owned paths be widened to the server's push handler and the history module? The held agent can't be recorded as a co-author of the device's merge inside crates/vault-core/src/sync and app/src-tauri/tests alone. → Widen owns to crates/allmend-server/src/http/sync.rs (check membership only for the `user:` co-authors and pass `agent:` ones through when the recorded actor is a person or device), crates/allmend-server/src/moving.rs plus its tests if needed, crates/allmend-server/tests, and crates/vault-core/src/history (let Coauthorship hold `agent:` co-authors without a session on a non-agent change; sessions stay people-only). Then build it in sync/attribution.rs (pushed_by/hold_back add the held agent as co-author of a merged file) and sync/client.rs, with tests against MemoryServer and the real server. (recommended) (changed from what was built) (agent (main session), 2026-12-25) → docs/decisions/2026-12-25-tasks-app-sync-37-38-and-41-own-the-files-their-builds-need-.md (task app-sync/38)
- A204. Can task app-sync/41 own app/src-tauri/src/lib.rs and app/src-tauri/tests/core_bridge.rs? The new shell commands can't be reached without them. → Add app/src-tauri/src/lib.rs and app/src-tauri/tests/core_bridge.rs to the task's owns and build it as briefed: four commands (accounts_set_operator, accounts_set_signup, accounts_set_account_disabled, accounts_remove_account), registered and counted 27 -> 31. Optionally also add app/src-tauri/tests/hosting.rs for the end-to-end shell tests; otherwise they go in the unit tests under src/accounts, as agents.rs does. (changed from what was built) (agent (main session), 2026-12-25) → docs/decisions/2026-12-25-tasks-app-sync-37-38-and-41-own-the-files-their-builds-need-.md (task app-sync/41)
- A222. ServerPage.userId and ServerAccount.operator/disabled stay optional, and ServerInfo.storagePerAccount was made optional, though every producer now always sets them → Make every adapter report them: make the fields required and delete the guard and its test, citing the decision (changed from what was built) (agent (main session), 2026-12-25) → docs/decisions/2026-12-25-the-server-page-s-account-fields-are-required-every-platform.md (answer task app-sync/45)
