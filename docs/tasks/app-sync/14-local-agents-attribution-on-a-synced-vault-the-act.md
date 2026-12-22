---
title: 'Local agents'' attribution on a synced vault: the actor in a push (step 15, part a)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server, crates/vault-core/src/sync, crates/vault-mcp, app/src, app/src-tauri, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/04]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [crates/allmend-server/tests/db/cases/agent_attribution.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T06:54:38.164Z'
base: 9d120b51dab9a1e4fbfe5aa89c4c0f9c7fc6fa20
built: '2026-12-22T07:38:25.756Z'
built-tree: 0fe66d430d1fa79c65f91723798e74ff983571e8
units: [dependencies, vault-core-sync, vaultd, vaultd-http]
blocked-by:
---

## Brief

Narrowed on 2026-12-22 by the main session: this task is part (a), the actor in a push, its
validation and recording on the server. Part (b), per-agent tokens from Connect used by the local
MCP's pushes, moved to task app-sync/17, which also owns crates/vault-cli (the builder found the MCP's
sync client is made there).

Build step 15: §3.17 "Local agents on a synced vault" and §Q22 ((a) the device vouches for its
agents, with (b) per-agent tokens offered in Connect): the actor in a push, its validation and
recording on the server; per-agent tokens from Connect for the local MCP. Attribution and isolation
tests on a real server.

Read first: docs/proposals/app-sync.md (accepted; every §Q answered in "Q-a. Answers"), its
§5 "Tests and verification" and §3.14 "Spec changes in the build steps", CLAUDE.md, and the
decisions of 2026-12-19 and 2026-12-21 on app sync (`discipline decisions search app sync`).
Already built: step 8 (async `AsyncTransport`/`SyncClient::sync_async`, `block_on`; commit dab4780)
and step 3 (server: session cookie R-3.8.17, `POST /client-errors` R-3.8.18, `[web] dir`
R-3.8.19; commit b7c921b). Update the spec where behaviour changes, record conventions as decisions
or in "Built", and mark anything the proposal says "(verify)" that you could not verify as an
assumption (`discipline assumptions add`).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

Part (a), the device vouches for its agents (§3.17, §Q22 (a)), is built; part (b), per-agent
tokens from Connect for the local MCP, is not: see "Not built" below.

- **Server:** `POST /vaults/{id}/changes` takes `actor?`; one rule, `vault_core::sync::pushed_actor`,
  used by `allmend-server` and the in-process `MemoryServer` (R-3.9.14, R-3.9.8, R-3.9.3). Refusals
  are 422 `validation_failed` on `actor`; authorization unchanged; a replay needs the same actor.
- **Client:** `SyncClient::attribute` follows history's content chain from each op's base to what
  is pushed; a round groups ops by actor and pushes one actor per change; a confirmed claim goes as
  its agent (R-3.4.27). Transports gained `push_as` (`push` is `push_as` with no actor).
- **Spec:** R-3.4.27, R-3.9.3, R-3.9.8, new R-3.9.14; docs/spec/03 "Attribution", 04 "Push".
  Decision 2026-12-22-a-device-vouches-for-its-agents-in-a-push-with-no-new-field-.
- **Conventions:** who vouched is the change's `device` (no `vouched_by` field); an agent's push
  takes the spelling of its newest write; a file that existed before the agent changed it and
  never synced is the person's.
- **Assumption (reported to the workflow):** a file a person (or a second agent, or an outside
  program) also changed since its base is pushed as the person's (R-3.4.27, assumed 2026-12-22).
- **Tests:** `crates/allmend-server/tests/db/cases/agent_attribution.rs` (SQLite and Postgres, real
  SeaweedFS, and the real HTTP client for a whole round), `crates/vault-core/src/sync/tests/attribution.rs`,
  `sync/tests/confirm.rs` (a claim as the agent), unit and property tests in `sync/attribution.rs`.

### Not built

Part (b): the local `allmend mcp` would use the agent's own token for its pushes (its confirmed
claims). The MCP's sync client is made in `crates/vault-cli` (`remote::claim_confirm`, `mcp` in
`commands.rs`), outside this task's paths; Connect issuing and storing a token that nothing uses
would be a claim the code does not keep. Needs a follow-up task owning `crates/vault-cli` beside
`app/src-tauri`, `app/src` and `crates/vault-core/src/sync/account`.

Checked again by a second build pass: the local MCP pushes only its confirmed claims; an agent's
file writes are pushed by whoever syncs the folder, the app (`app/src-tauri`, owned) or
`allmend sync` / `allmend watch` (`crates/vault-cli`, not owned). Using the agent's token in the
app's rounds alone would let the same agent's work through as vouched-for whenever the CLI syncs
it, so the server's role and revocation would hold on one path only. The follow-up also needs a
product answer: what a round does when the server refuses an agent's token (revoked, or a viewer):
hold that agent's changes locally and report it, or push them vouched-for by the device as in (a).
