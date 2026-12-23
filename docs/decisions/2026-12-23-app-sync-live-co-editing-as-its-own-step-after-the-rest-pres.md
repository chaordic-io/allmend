---
title: 'App sync: live co-editing as its own step after the rest, presence for members, two sign-in doors, hosting as configuration, devices vouch for their agents'
date: 2026-12-23
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.173, R-3.6.174, R-3.6.175, R-3.6.176, R-3.6.177, R-3.6.178, R-3.8.20, R-3.8.21, R-3.8.22, R-3.8.23, R-3.8.24, R-3.9.14, R-3.9.15, R-3.9.16, R-3.9.17, R-3.9.18]
tests: [crates/allmend-server/tests/db/cases/live.rs, crates/allmend-server/tests/db/cases/hosting.rs, crates/allmend-server/tests/db/cases/vault_move.rs, crates/allmend-server/tests/db/cases/agent_attribution.rs, crates/allmend-server/tests/db/cases/replicas.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/app-sync.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The questions docs/proposals/app-sync.md added on 2026-12-01 for live co-editing (§3.15), hosting
(§3.16) and local agents on a synced vault (§3.17), each with a recommendation. The product owner,
2026-12-01, on §Q14 to §Q21: "I agree to all"; on §Q22: "take your recommendations". Recorded
here at the proposal's wrap-up (task app-sync/16, step 11): the 2026-12-19 decisions recorded the
other answers, and the build's technical decisions of 2026-12-22 cite these, but no decision held
them.

## Decision

Each question takes its recommended answer, (a):

- **§Q14, when live co-editing comes:** as its own step after the proposal's other steps, once
  sync with merge and conflict cards is in (they lose nothing). Built that way: task app-sync/15
  ran after the sync, hosting and replica steps.
- **§Q15, presence and privacy:** members of a vault see who has a note open; a person can turn
  sharing their presence off, and then never joins a session (their edits merge as today)
  (R-3.6.178, R-3.9.15).
- **§Q16, attribution and undo:** a session's writes record every participant as authors, each
  person's Ctrl+Z undoes only their own typing, and the Changes feed can undo the session as a
  whole. Built: the per-person undo. Not built: co-authors and the session's undo as a whole
  (history has no co-author field and a push carries one actor); the writer is recorded alone,
  assumed until the owner answers docs/assumptions/app-sync.md#a116.
- **§Q17, how the app offers servers:** two doors on sign-in, the hosted service by name from the
  app's configuration, and "Your own server" (R-3.6.173).
- **§Q18, where SaaS-only parts live:** the open server has the generic hooks (quotas, `GET /info`,
  the operator's listing) behind configuration; anything only the hosted service needs goes in a
  small separate service of ours (R-3.8.20, R-3.8.21). One code path (E4).
- **§Q19, finding a self-hosted server:** invite links carry the server's address, and
  `/.well-known/allmend` on a domain lets people sign in with an email or a domain (R-3.8.22,
  R-3.6.174).
- **§Q20, administering a self-hosted server:** a "Server" page for the operator, plus the CLI
  (R-3.6.175, R-3.8.23).
- **§Q21, moving a vault between SaaS and self-hosted:** both ways with history, export then
  import, in the smoke run (R-3.8.24).
- **§Q22, local agents' changes on the server:** the device vouches for its agents: a push carries
  the actor and the server records `agent:<name>` with the device that vouched (R-3.9.14); plus
  per-agent server tokens offered in Connect for agents that should be held to a role on the
  server. The vouching is built (task app-sync/14); the per-agent tokens are task app-sync/17, not
  built yet.

## Alternatives turned down

- §Q14: live co-editing inside the sync steps (b), which would have put a CRDT session in front of
  a merge path not yet run for real; or after notifications (c), later than the owner wanted.
- §Q15: presence always on (b), with no way to keep one's open notes private; presence only inside
  a session (c), which tells nobody a session is possible.
- §Q16: the writer recorded alone (b) as the rule (it stands only as the assumption above); each
  participant's edits as separate changes (c), many small changes in history.
- §Q17: an address field only (b), the hosted service typed like any other; cloud only in store
  builds and own server only in downloads (c), two products to test.
- §Q18: everything in the open server (b), so self-hosters carry SaaS code; a SaaS fork (c), two
  code paths.
- §Q19: invite links only (b), or a typed address only (c).
- §Q20: the CLI and the config file only (b).
- §Q21: export of the files only (b), leaving history behind on the old server (lock-in).
- §Q22: only per-agent tokens (b), a token for every local agent before its work is named
  rightly; leaving it (c), so an agent's synced work counts as its person's on every other device.
