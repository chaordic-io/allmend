---
title: 'A claim is one compare-and-swap re-checked under the lock, and server-confirmed when a server is set'
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [mcp, sync]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.79, R-3.4.30, R-3.10.30, R-3.13.8]
tests:
  - crates/vault-core/src/session/tests/claims.rs
  - crates/vault-core/src/sync/tests/confirm.rs
  - crates/vault-cli/tests/claims.rs
  - crates/vault-mcp/tests/mcp.rs (r_3_3_79_claim_task_and_release_task_through_mcp)
  - crates/mimirbased/tests/db/cases/mcp_http.rs (mcp_sessions_are_claim_instances)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building docs/proposals/agent-collaboration.md step 3 (the conditional claim) on the product
decision docs/decisions/2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h.md.
The proposal: "A claim is additionally conditional … Needed because a retried write re-applies
its op to the current text (R-3.3.6), which would overwrite another claim", and "Server
configured: a claim succeeds only once the server has committed it (write + immediate push; the
server already refuses an out-of-date base); offline, a claim is refused".

## Decision

- **One compare-and-swap, decided on the text it replaces.** `Vault::write_claim` runs the
  claim's decision (`ops::decide_claim`, pure) inside the vault's write lock on the note's current
  text, together with the history lookup of the task's standing claim, and writes in the same
  locked step. When another program changes the file between the read and the swap, the attempt
  runs again from a fresh read, so the condition is checked again; it never re-applies an
  earlier decision (unlike ordinary ops, R-3.3.6). Several threads or processes on one folder
  therefore have exactly one winner (the write lock serialises them, R-3.3.7).
- **The instance lives in history, not the file.** The claim's history record carries a claim
  note (`claim: {task, action, by, instance, assigned}`); a release writes one with `action:
  release`. A claim "stands" while it is the task's latest note and every later version of the
  note keeps the task as the claim left it (open, the claim status, the claimant assigned); a
  person's edit in between ends it. When nothing in the file changes (a vault without statuses,
  the claimant already assigned), the record has the same before and after hashes and carries the
  note alone, as a merge's decisions are kept (R-3.4.24). Compaction never merges a claim's
  record.
- **Stale is worked out, never written**: from history's changes of the task (its line and
  description) within the vault's `claim_stale_minutes`.
- **Server-confirmed**: `SyncClient::confirmed` takes the round lock, pulls, runs the local claim,
  pushes that one file alone at once; committed is success. A compare-and-swap conflict from the
  server (another device's write first) puts the local claim back (its before-version, with a
  release note, if the file still has the claim's version), pulls, and runs the claim again,
  which decides on the server's version. Transport failure before or after the write: the claim
  is put back and the answer is `offline` ("can't claim while offline"). The CLI and stdio MCP
  confirm when the vault has a remote (`.mimirbase/local/remote.json`); a remote whose client
  cannot be made (no login) refuses claims rather than making them locally. A release is
  confirmed the same way. The server's own MCP sessions write to the store directly, which is
  the commit.
- **Instances**: `--instance` (CLI, `mimirbase mcp`), else one per process; a remote MCP session's
  id (`Mcp-Session-Id`) on the server.

## Alternatives turned down

- Re-applying the claim's edit on retry (as `run_op` does): it would overwrite another claim, which
  is what the proposal says must not happen.
- Checking the condition before the write and writing with a plain compare-and-swap on the hash
  read then: correct too, but every concurrent change to another task of the same note would
  fail the claim (it conflicts on the whole file); deciding under the lock on the current text
  fails it only when the task itself is taken.
- An instance id in the task line (`@claimed(…)`): turned down by the product decision.
- A lock file per task, or OS file locks: other programs don't honour them, synced folders
  break them (proposal "Direct edits", "No locks").
- Server-confirmed by a normal sync round after the local write: the round's merge would keep
  both claims (`@assign` is a set) when the other device's claim came first.
- A dedicated claim endpoint on the server: the existing push already refuses an out-of-date
  base (R-3.9.3); one more endpoint would be a second way to write.

## Conventions taken during the build

- `mimirbase claim`/`release` exit 7 when refused (6 when the server cannot confirm), so scripts
  tell "someone else has it" from other failures; MCP answers `claim_refused` with the reason and
  the hold as data, `offline` and `sync_error` for an unconfirmed claim.
- `next` runs Today's order (`sort: p, due`) over the assignee's open, unblocked tasks and takes
  the first a claim would take; `next --claim` moves on to the next one when another claimant
  takes it first (10 tries). A task without an `@id` gets one first.
- On another device the holder is named without its instance (the instance is only in the
  claiming device's history): the claim is refused all the same.
