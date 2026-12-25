---
title: 'The owner changes eleven assumptions (2026-12-25): an operator role that can be handed over, account management, a storage quota, upload progress, agent tokens on sign-out and for cloud agents, the CLI trusts pinned certificates, notices in the server image, a badge on More, a held agent credited as co-author, the Tailscale guide linked'
date: 2026-12-25
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/assumptions/app-sync.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner's answers in chat on 2026-12-25 to the open assumptions (see decision
2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md for the session). These
eleven changed what was built; the owner's words are quoted where they gave their own.

## Decision

1. **Operator role (app-sync A80).** "I think: first account by default, operator role can then be
   handed over or shared with others (to reduce bus factor)". The first account (oldest by
   created_at, then id) is the operator until a role is stored: an operator can make other accounts
   operators and stop being one. The role lives only
   in the server's account database (never in vault files).
2. **Account management (A81).** On the Server page an operator can also change the sign-up mode and
   disable or remove accounts.
3. **Storage quota (A73).** [hosted] gets a storage quota per account, beside vaults per account and
   members per vault; a push or upload past it is refused like the other quotas (403
   quota_exceeded).
4. **Upload progress (A15, A38, A43).** Upload shows "Uploading N of M files", from the round's
   batch progress sent by the shell.
5. **More badge (A70).** On a phone, More in the bottom bar shows a dot or a count when something in
   the drawer needs attention (waiting decisions, conflicts).
6. **Sign-out and agent tokens (A130).** Signing out of a server also revokes and forgets the agent
   tokens this computer keeps for that server.
7. **A token for a cloud agent (A134).** "An agent in the cloud" in Connect also issues a
   role-scoped token (viewer or editor, for the chosen vault) and shows its secret once to copy,
   beside the address, for hosted agents that can't sign in through OAuth.
8. **The CLI trusts the pinned certificate (A10).** `allmend` also trusts the certificate
   fingerprint the app pinned for a server (accounts.json), as the app does.
9. **Notices in the server image (A64, A104).** The server image ships a generated
   THIRD-PARTY-NOTICES file for the web app's npm packages and the server's crates, made the same
   way as the desktop bundles' (R-3.6.145).
10. **A held agent is credited (A145).** When a merge brings a held agent's text out under another
    device's change, the agent is named as a co-author of that change (co-authors exist since task
    app-sync/22), so its text is never the device's alone.
11. **The Tailscale guide (A110).** It stays at docs/guides/home-server-on-tailscale.md and
    deploy/README.md links to it.

## Alternatives turned down

- The built options of each item (listed in the checklists), which the owner changed.
- A80: an operator email in the config file, or a role with no default.
- A145: holding the whole merged file until the agent's sign-in is renewed.

## Conventions taken during the build

Marked assumed in the spec, for the owner to confirm: the last operator can't give the role up (so a
server always has one); a sign-up mode set on the Server page is stored in the database and wins
over the config file's until it is set back.
