---
title: Approvals — human-in-the-loop gates for agents, enforced by the server and verifiable by other systems
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-28
area: [server, mcp]
decisions: [2026-11-28-approvals-gate-agents-and-grow-into-an-approval-and-privilege-proxy]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. Statements about standards and third-party behaviour are marked **(verify)** until checked
> against the primary source. The spec and `docs/decisions/` are updated in the build steps.

## Request (verbatim)

"Would it be possible (or even desirable) to allow the human-agent collaboration to also stretch to
"human-in-the-loop" style approvals? And how could this work, across a heterogenous set of systems,
such that an agent couldn't go rogue and by-pass humans by using their identity/tokens?" Then: "Can
we turn this into a proposal, to be queued somewhere, probably last on the list, after sync server?
I kind of like the idea of Allmend being both a notes+todo app for people organizing their work,
as well as a coordination tool for humans and agents collaborating." (product owner, 2026-11-28)

## Summary

- **Two kinds of approval.** *Inside Allmend:* an agent token with an approval policy makes
  pending changes (a diff in the Changes feed) that take effect only when a person approves them.
  *Outside Allmend:* an agent asks for approval of an action elsewhere (deploy, send, pay, merge);
  a person approves; the server issues a signed, single-use proof that the other system checks before
  acting.
- **An approval is real only if the server can prove a person gave it:** approvals live on the
  server, never in vault files (like membership, roles and tokens, CLAUDE.md); agent tokens can never
  approve (by token type); approving needs a fresh passkey/WebAuthn check with user verification, so
  a stolen session, cookie or CLI token cannot approve.
- **Bound to the action:** the proof names a hash of the exact action's parameters, a scope, an
  expiry and a nonce; it can't be replayed for another action.
- **Verifiable anywhere:** a signed JWT with the server's public keys at a JWKS endpoint, checkable
  by a CI gate, a script, an email or payment wrapper, or an MCP tool proxy with standard libraries
  **(verify the profile: JWS/JWT, RFC 7515/7519; JWKS, RFC 7517)**.
- **For agents:** MCP `request_approval`, `get_approval`; `allmend approval request|wait|get`;
  waiting through the event stream ("waking up on events").
- **Honest limits:** without a server there is no guarantee (an agent running as the user can do
  what the user can); and only systems that check the proof are protected (an agent holding a raw
  key to a payment API can skip Allmend).
- **When:** last in the queue, after app sync and the sync server work; it needs agent identities,
  the decision handoff and waking on events (docs/proposals/agent-collaboration.md), review mode, and
  passkeys on the server. About 4–5 build days (§6).
- **App sync is built** (2026-12-23, docs/proposals/app-sync.md "Built"): a person signs in to the
  server from the desktop and web apps, a claim in a synced vault is confirmed by the server
  (R-3.4.30), and a local agent's synced change reaches the server as that agent, vouched for by
  its device (R-3.9.14). Still before this proposal: review mode and waking on events
  (agent-collaboration step 6), passkeys on the server, and per-agent server tokens for local
  agents (app-sync task 17), which a server-enforced approval of a local agent's action needs.

## Assumptions

None beyond §Q.

## Purpose fit

Section 0 positions Allmend as "a shared workspace where people and their agents work as equals",
with "the same accountability" and "their own identity and permissions". Approvals are where that
accountability gets teeth: agents act on their own up to a line people draw, and the line holds even
against an agent that tries to step over it. The product owner's framing (2026-11-28): both "a
notes+todo app for people organizing their work" and "a coordination tool for humans and agents
collaborating" (§Q1 asks whether section 0 says so). No non-goal is crossed: approvals are
per-vault policies, not permissions finer than a vault for reading.

## 1. Current state

- Agent tokens per vault, editor or read-only, revocable, every change credited (SPEC R-2.4, R-2.6).
- Planned, not built: assignees, `@blocked-by`, the decision handoff, conditional claims and claim
  modes, waking on events, review mode (docs/proposals/agent-collaboration.md;
  docs/decisions/2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h.md).
- No passkeys, no approvals, no signing keys on the server; the apps don't sync yet (app sync later).

## 2. Requirements and sources

- **WebAuthn Level 2/3, user verification (`userVerification: "required"`)** proves a person was
  present at the authenticator for that ceremony **(verify, W3C WebAuthn)**; the challenge binds it
  to the approval being granted *(convention)*.
- **JWS / JWT / JWKS** (RFC 7515, 7519, 7517) for the proof and its keys **(verify)**; key rotation
  with overlapping validity.
- **MCP elicitation** (the server asking the user through the client) is not used for approval: the
  client is the agent's own software, so it proves nothing **(verify the MCP spec's current text)**.
- E7 (secure by default) and E9 (observable): every request, grant, refusal, use and expiry is a
  history record and a metric; no approval content in logs beyond ids.

## 3. Design

### 3.1 Approval policies

- Per agent token, set by an owner (beside its role and claim mode): which of its actions need
  approval: completing or cancelling tasks, deleting anything, writing in given folders, every write,
  or none; plus external actions it requests explicitly *(the defaults are §Q2)*.
- Who may approve: §Q3. A person can't approve their own request made through an agent token they
  own *(convention: optional "four eyes" per vault, §Q4)*.

### 3.2 Inside Allmend: pending changes

- A gated write is not applied; the server keeps it as a pending change (op, base revision, actor,
  reason); the vault files show nothing until approved *(convention)*. The Changes feed lists pending
  changes with their diff, Approve and Reject; approving applies the op on the current text (as any
  write, R-3.3.6), with the agent as author and the approver recorded; a conflict becomes a conflict
  callout as usual (never lose an edit).
- Pending changes expire after a time (§Q5); rejected and expired ones stay in history.

### 3.3 Outside Allmend: proofs

- `request_approval { action, parameters, summary, scope, expires_in }`: the server stores the
  request, hashes the canonical parameters (JCS, RFC 8785 **(verify)**), and notifies the approvers
  (a task assigned to them, a notification).
- Approving (app or web, with a passkey ceremony) makes a proof: a JWS with `sub` (approver),
  `act` (agent token), `vault`, `action`, `params_hash`, `scope`, `exp`, `jti` (single use), signed by
  the server's key (Ed25519) *(convention)*; JWKS at `/.well-known/jwks.json`.
- The checking system verifies signature, expiry and `params_hash` against what it is about to do,
  and spends `jti` once (either itself, or by `POST /approvals/{jti}/use` on the server, §Q6).
- Ready-made checkers: a small verify library (Rust and TypeScript), an `allmend approval verify`
  command for scripts and CI, and a guide for wrapping a tool so agents get only the gated wrapper,
  never the raw key.

### 3.4 Identities and the "rogue agent" cases

| Attack | Defence |
|---|---|
| Agent ticks an approval checkbox in a markdown file | Approvals are never read from files |
| Agent uses its own token to approve | Agent tokens can't approve (server, by token type) |
| Agent reads the person's CLI device token or browser cookie | Approving needs a fresh passkey ceremony with user verification |
| Agent replays an old approval for a new action | `params_hash`, `exp` and single-use `jti` |
| Agent asks for a harmless-looking approval | The approval shows the exact parameters and the summary side by side; the hash binds them |
| Agent holds a raw key to the external system | Out of scope by design: guide says give agents gated wrappers only |
| Local vault, no server | No guarantee; approvals are a workflow there, the UI says so |

### 3.5 Later: the approval and privilege proxy, as an MCP and OpenAPI gateway

Product owner, 2026-11-28: "the key thing here is, we want to build something that can act as an
approval proxy to do real actions on real systems that are not built by us"; then, on plugins: "I'd
like to avoid having to build plugins in this monolithic codebase, it should be possible to build as
standalone git repositories, just following an API, then point our sync server to a URL and some
configuration", and "it would be good if actions available in those plugins would get exposed as
possible actions in our MCP, such that we can apply our access rules/Human-in-the-loop rules";
agreed to the gateway design ("I'm ok with taking your recommendations"). Decision: docs/decisions/2026-11-28-third-party-actions-come-through-an-mcp-and-openapi-gateway.md.

- **The plugin API is MCP itself, plus OpenAPI.** A third-party system is added as an upstream: an
  MCP server (any language, any repository, run by its publisher or by the operator) at a URL, or an
  OpenAPI spec whose operations become tools; configuration gives its credentials, the tools to
  expose and the policy. Nothing is built into our codebase; providers publish theirs as they already
  publish MCP servers.
- **The gateway:** `allmend-server` connects to each upstream, lists its tools and offers them through its
  own MCP endpoint, namespaced (`github.create_issue`, `stripe.refund`), so agents talk only to
  Allmend. Upstream credentials (OAuth as MCP specifies, or API keys) are held in the server's
  secret store and never reach agents.
- **Policy per agent token and tool,** with rules over the arguments ("refunds over €100 need
  approval"): each call is allowed, held for approval (§3.3, the exact tool and arguments shown,
  approved with a passkey), or refused; every call is in history with agent, approver and outcome.
  MCP's tool annotations (`readOnlyHint`, `destructiveHint`, `openWorldHint` **(verify the current
  MCP spec)**) give default policies; an optional extension of ours lets a provider add an approval
  summary template ("Refund {amount} to {customer}"); tools without either work with policies set by
  hand.
- **Procedures:** a procedure step can name a gateway tool; the agent running it calls through the
  gateway, so a procedure's decision points and the gateway's holds are one approval inbox, one
  history and one set of rules (docs/proposals/procedures.md).
- **Safety:** each upstream tool's definition is pinned by hash, and a changed definition suspends
  the tool until an owner re-approves it (tool poisoning, "rug pulls"); results are marked untrusted
  data for agents and never acted on by Allmend; upstreams run outside our process; the raw HTTP
  proxy stays only as a fallback for an API without a spec.
- **Identity:** calls are made with the vault's upstream credential on behalf of a named person and
  agent, both recorded; where the upstream supports it (OAuth token exchange, RFC 8693 **(verify)**),
  as the approving person.
- This step comes after §3.1–3.4 are built and used.

### 3.6 Surfaces

App and web: an "Approvals" inbox (pending changes and action requests), counts in the sidebar,
Approve/Reject with the passkey prompt. MCP: `request_approval`, `get_approval`, `list_approvals`.
CLI: `allmend approval request|wait|get|verify`. Server: the endpoints, JWKS, key rotation.

## 4. Options considered

- **Approval as a ticked task in the vault:** turned down: an agent with file access can tick it.
- **Trusting any human session (cookie or device token) to approve:** turned down: an agent on the
  same machine may read them; user verification at approval time is the line.
- **MCP elicitation through the agent's client:** turned down: the agent controls the client.
- **A workflow engine with a connector per external system:** turned down: many moving parts (E1).
  Allmend carrying out actions itself is not turned down: it is §3.5, through a generic HTTP and MCP
  proxy instead of connectors (changed 2026-11-28 at the product owner's request).
- **Opaque approval ids checked by calling the server:** kept as an option (§Q6) beside self-
  contained signed proofs, for systems that can't verify signatures.

## 5. Tests and verification

- Security tests against the real server: an agent token can't approve; a device token or cookie
  without a passkey ceremony can't; a replayed or altered proof is refused; an expired one is
  refused; `jti` is single use under concurrency; a cross-vault proof is refused (tenant isolation).
- Property tests: the parameter hash is canonical (order and whitespace of JSON don't change it).
- WebAuthn with a virtual authenticator in the browser e2e suite **(verify Playwright's support)**.
- A worked example in CI: a deploy gate that refuses without a valid proof.
- The review loop's security lens on every step; an external review before it is called secure.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Passkeys on the server (register, user-verified ceremony), required for approving | ~1 day |
| 2 | Approval policies on agent tokens; pending changes for gated writes; the Approvals inbox | ~1.5 days |
| 3 | External approvals: request, approve, signed proofs, JWKS, key rotation, single use | ~1 day |
| 4 | MCP and CLI; verify libraries and `approval verify`; the agent guide; the gated-wrapper guide | ~1 day |
| 5 | Later: the MCP and OpenAPI gateway (§3.5): upstreams, secret store, policies, pinned definitions | ~2 days |

## Q. Questions for the user

1. **Positioning:** should section 0 say Allmend is both "a notes and tasks app for people
   organising their work" and "a coordination tool for people and agents"? Options: (a) yes, in
   Positioning *(recommended: it is how the product owner describes it)*; (b) not yet, after approvals
   are built.
2. **Default policy for a new agent token:** (a) no approval needed, owners turn gates on
   *(recommended: today's behaviour, opt-in safety)*; (b) deletes and completions need approval by
   default.
3. **Who may approve:** (a) owners and editors *(recommended)*; (b) owners only; (c) per policy.
4. **Four eyes:** an option per vault so the person who set an agent going can't approve its
   requests themselves? (a) offered, off by default *(recommended)*; (b) not offered.
5. **Expiry:** pending changes and action requests expire after (a) 7 days *(recommended)*;
   (b) 24 hours; (c) never.
6. **Proof checking:** (a) self-contained signed proofs, plus an online "use" call for single use
   *(recommended)*; (b) online check only (simpler, needs the server reachable).
7. **Queue position:** (a) last, after app sync and the sync server work *(as asked)*.
8. **The proxy's secret store** (§3.5, asked when it is built): (a) encrypted in the server's database
   with a key from the operator's environment or KMS *(recommended)*; (b) an external vault (HashiCorp
   Vault, a cloud secret manager) only.

9. **The proxy's plugin API:** settled 2026-11-28: MCP servers and OpenAPI specs, with our optional
   approval-summary annotation (§3.5).

## Q-a. Answers

§Q1–7 as recommended (product owner, 2026-11-28: "I think take your recommendations."); section 0's
Positioning now says it, worded as "two things in one" (the product owner: "the wording can be
improved slightly, but it is correct"). The direction toward an approval and privilege proxy (§3.5)
was added at the same time. §Q8 is asked when step 5 is built.

## Built
