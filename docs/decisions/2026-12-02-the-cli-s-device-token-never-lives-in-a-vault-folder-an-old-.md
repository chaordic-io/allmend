---
title: 'The CLI''s device token never lives in a vault folder; an old one is deleted unread, never imported'
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [security, sync]       # one or two of the spec's areas, e.g. invoicing
spec: ["3.3"]                # the docs/SPEC.md section(s)
tests:                       # the tests that pin it
  - crates/vault-cli/tests/sync_e2e.rs r_3_3_61_login_clone_sync_watch_and_tokens_against_allmend_server
  - crates/vault-cli/src/remote.rs r_3_3_61_the_user_credentials_file_comes_from_the_environment
  - crates/vault-cli/tests/cli.rs r_3_3_61_a_planted_vault_login_is_deleted_never_stored
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Decision 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va (2), taken on the
product owner's standing instruction: the CLI's device token leaves `.allmend/local/credentials`
(readable by any agent working in the vault) before the first release, built in the publishing
pass (docs/proposals/publishing-pass.md §3.3; docs/proposals/app-sync.md §Q12 (a)). This decision
records how it was built, and what happens to a token an earlier version already wrote there.

## Decision

- `allmend login` stores the token in the OS keychain, else in the user's owner-only credentials
  file: `$XDG_CONFIG_HOME/allmend/credentials`, else `%APPDATA%\allmend\credentials` on Windows,
  else `~/.config/allmend/credentials` (an empty variable counts as unset). Never in a vault, also
  when the command runs inside one. Lookup: the keychain, then the user's file.
- `allmend clone` writes no credentials into the new vault.
- An old `.allmend/local/credentials` in a vault is never imported or used. The first command
  that looks up a login there (sync, watch, token create, a claim confirmed by the server) or logs
  in there deletes it unread and says so on stderr in one `note:` line. A file that cannot be
  deleted is a warning, and the command still runs. With no login for the server stored outside
  the vault, the command fails (exit 1) with "not logged in to <server>: the old sync login in the
  vault folder was removed for safety and is not used; run `allmend login <server>` once".
  (Changed the same day; see "Revision" below. Before, each entry was moved to the keychain or
  the user's file.)
- One login per server and user (the vault no longer holds a second one per folder).
- Spec: docs/SPEC.md R-3.3.61, R-3.3.63.

## Revision (2026-12-02): delete, never import

Trigger: a security finding of the review loop (unit vault-cli). Agents working in a vault can
write `.allmend/local/credentials` as well as read it. Moving its entries user-wide let an agent
plant a token for an account it controls (and point `.allmend/local/remote.json` at the user's
server): the import installed that token in the keychain or the user's file, so the user's later
syncs of every vault on that server went to the agent's account. Decided by an agent on the most
conservative reading (security), assumed 2026-12-02; confirmed by the product owner on
2026-12-03 ("your recommendation on all.", decision
2026-12-03-the-publishing-pass-s-assumed-answers-are-confirmed-holder-s).

- The old file is deleted unread; nothing in it is stored or used. A user whose only login was in
  the vault logs in once more (`allmend login <server>`), and the failure says so.
- A file that cannot be read or parsed is no longer special: it is never read, so it is deleted
  like any other (the earlier rule, leave it in place so a login is never deleted unread, only
  served the import). A file that cannot be deleted stays a warning, and the command runs with the
  login stored outside, never with the vault's.
- Turned down:
  - Import only an entry for the vault's own server (`remote.json`): the agent can write
    `remote.json` too, so it names whatever server the planted token is for.
  - Import, but never over a login already stored (the earlier rule): exactly the attack, when the
    user has no login stored yet for that server, which is the case the import existed for.
  - Import after asking on the terminal: commands run unattended (watch, agents calling the CLI),
    and a prompt cannot show the user whose account a token belongs to.
  - Keep reading the old file without importing it: the vault's token would still drive the
    command, so the same attack works per vault.
- Spec: docs/SPEC.md R-3.3.61.

## Alternatives turned down

- Stop reading the old file and ask the user to log in again, leaving the file: safe, but leaves
  the token in the folder agents read until someone deletes it by hand. (Asking to log in again
  is now the rule, with the file deleted.)
- Keep reading the old file without deleting it: the token stays in the vault indefinitely.
- Keep `.allmend/local/credentials` as a per-vault fallback (the earlier design): any agent in the
  vault, the product's core use, could read a credential that grants the device's access.

## Conventions taken during the build

- `%APPDATA%` as the Windows fallback when `XDG_CONFIG_HOME` is unset: Windows rarely sets `HOME`,
  and the vault file used to cover that case; the keychain (Credential Manager) is the normal place
  there anyway.
- (Superseded by the revision above.) The vault's entry for a server already stored outside was
  dropped rather than overwriting the stored one; an old file that could not be read or parsed was
  left in place with a warning, so a login was never deleted unread (found by the review loop).
- A file that is gone by the time it is deleted (two `allmend` processes at once) is passed over
  silently; the other process reports it.
- A symbolic link at the old file's place is removed itself, never followed.
