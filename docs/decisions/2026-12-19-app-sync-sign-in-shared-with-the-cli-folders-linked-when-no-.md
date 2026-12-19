---
title: 'App sync: sign-in shared with the CLI, folders linked when no file differs, self-signed certificates after a warning'
date: 2026-12-19
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: []                     # written in app-sync's build steps (§3.14)
tests: []                    # app-sync §5
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/app-sync.md
---

## Trigger

The open questions of docs/proposals/app-sync.md, put to the product owner one by one on
2026-12-19, each with a recommendation.

## Decision

- §Q1: the desktop app and the CLI share one keychain entry per server (one device per machine);
  without a keychain an owner-only file in the user's config folder, never in a vault.
- §Q3: a folder with files links to a server vault with files when no file differs: equal files
  (same SHA-256) are synced at once, files on one side only go to the other; a file that differs on
  both sides refuses the link and is listed, with Upload as a new vault and Open in a new folder.
- §Q4: certificates the OS trusts, and a self-signed one only after a warning with its SHA-256
  fingerprint that the user accepts: "For self-signed SSL: have to warn and user needs to accept
  it." The fingerprint is pinned per server; another certificate warns again with both. Plain
  `http` only to the device itself. On the web the browser decides (app-sync §3.11).
- §Q5: revoking a device stops its sync; its files stay. §Q6: signing out keeps the vaults, and
  waiting edits are pushed after signing in again. §Q7: signed in, "me" is the member's handle in
  that vault. §Q8: one sync indicator with the most urgent state, each vault's state a click away.
  §Q9: one account per server per device. §Q10: "Keep theirs" is disabled once the local text
  changed; the callout format stays.
- §Q11: accounts, devices and vaults; agent tokens listed and revoked in Settings → Agents. "As long
  as we have a path to 2-3 that doesnt require huge rework, go with 1": creating agent tokens and
  inviting people and managing members in the app come later as UI on server endpoints that exist
  (R-3.8.7, R-3.8.8); Settings → Vaults shows members and roles read-only from the start.
- §Q25: the web app lists the account's server vaults after sign-in; each opens on a tap.
- §Q26: the phone's bottom bar is Today, Upcoming, Inbox, Notes and More; capture is a round
  button above it; search is in the top bar.

## Alternatives turned down

- §Q3: never linking a folder with files (the earlier recommendation): a vault moved between
  servers, or a folder restored from a backup, could not be linked; merging every file without a
  base doubles shared text; the server winning leaves conflict copies everywhere.
- §Q4: OS-trusted certificates only: a home server without a public name would need its own CA
  installed on every device. An "ignore certificate errors" switch stays turned down.
- §Q5: a remote wipe of a revoked device. §Q6: offering to remove vaults at sign-out. §Q7: "Take
  this" assigning nobody. §Q8: an indicator per vault. §Q9: several accounts per server. §Q10: a
  new callout format. §Q11: agent-token creation and sharing now. §Q25: opening every vault at
  sign-in, or one at a time from the vault menu. §Q26: capture in the bar's middle and search in
  the bar.
