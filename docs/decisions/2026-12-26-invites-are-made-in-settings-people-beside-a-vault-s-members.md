---
title: 'Invites are made in Settings → People beside a vault''s members, by its owner, at the server''s default validity'
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.123, R-3.6.170, R-3.8.8]                     # the docs/SPEC.md section(s)
tests: [app/src/shell/people/VaultInvites.test.tsx, app/src/test/e2e/invites.e2e.ts, app/src-tauri/tests/invites.rs]                     # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: open-vaults-and-unknown-projects/06                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-26: "How/where can I invite someone?" Told that invites were the
server's API only, since app-sync §Q11 put invites and roles
in the app later, with an **Invite…** button beside a vault's members offered: "Can we add the
invite as well to this batch?" (docs/proposals/open-vaults-and-unknown-projects.md, Request;
task 06). App-sync §Q11 had already named the place: the members list, read-only from the start,
"the place where Invite and role changes go later" *(convention)*.

## Decision

- Beside a vault's members in Settings → People (R-3.6.123), for a vault on a server and only when
  the server says the signed-in account is its owner (`GET /vaults/{id}`'s role, asked when the
  section shows), **Invite…** opens a dialog: the email address and the role, **Editor** first,
  or **Viewer** (owners are made by a role change, R-3.8.8). Made, it shows the invite link with
  **Copy link** and **Done**, and one line that the server sends no email, so the owner passes
  the link on. Refusals are said in the app's words: a member already, an open invite to that
  address, the vault's member quota (R-3.8.21), not an owner, the server out of reach, not an
  email address.
- Under the members the owner sees the vault's open invites (address, role, when it expires,
  `GET /vaults/{id}/invites`), each with **Revoke**, which asks in place first; the list is read
  again after an invite or a revoke. Anyone who is not an owner is shown none of it; an owner
  (by the members last heard) is told that inviting needs the server while it can't be reached.
- Both platforms: the desktop app through its shell's account client (`accounts_vault_invites`,
  `accounts_invite`, `accounts_revoke_invite`, by the open vault, whose server vault the shell
  knows), the web app through its own server client; `AccountsApi.vaultInvites`, `invite`,
  `revokeInvite`, optional where a platform has no server.
- Nothing of an invite is kept on the device or in the vault: invites, like memberships and roles,
  live only on the server.

## Alternatives turned down

- Role changes and removing members in the same batch: not asked for; they can follow in the same
  place, beside each member, on the endpoints the server has (`PATCH`/`DELETE
  /vaults/{id}/members/{user}`).
- Inviting from Settings → Vaults (each vault's sync row): the members, and so whom one invites
  beside, are under People (R-3.6.123); app-sync §Q11's convention put Invite there.
- A choice of validity in the dialog (1–30 days, which the server takes): left out, see below.
- Sending the invite by email from the server: the server sends no email yet (R-3.8.8).

## Conventions taken during the build

- The invite's validity is the server's default, 7 days (R-3.8.8); the app sends none and offers
  no choice, and the dialog says the date the link works until, from the server's answer.
- The dialog shows the link only, not the bare token: the link carries the token (R-3.8.22), and
  the desktop app's sign-in takes a pasted link (R-3.6.173).
- Settings → People reads a vault's people file again when the vault goes onto a server or off it
  (an Upload, a Disconnect), so the members and Invite… show without waiting for a file to change
  (found by the end-to-end journey; regression test in PeopleSection.test.tsx).
