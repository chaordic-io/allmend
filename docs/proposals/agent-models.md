---
title: Agent models — which model and client made each change, so scorecards compare models
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-02
area: [agents, history]
decisions: [2026-12-02-an-agent-s-identity-is-who-client-and-version-and-the-model-]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. Statements about laws, standards or third-party behaviour cite a source; those marked
> **(verify)** must be checked against the primary source before the step that implements them. The
> spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"is there _any_ way to also capture what model made the changes, otherwise the scorecards may not be
very useful?" (product owner, 2026-12-01)

After the answer (who, client and version from MCP, the model declared by the agent): "I agree.
Scorecards are useless without a model. Also, I think the results should go into insights. And
eventually (not now) when we have sync, we should optionally allow sharing of the scorecards (within
a team is a nobrainer), but also publicly, so we can get "real world evals" of how models/agents do
for types of tasks and complexity." (product owner, 2026-12-01)

On the second change offered with it (an undo counted as undone, reopened and reworked at once):
"your recommendation" (product owner, 2026-12-02).

## Summary

- **What:** every agent write in history records three parts of the agent's identity: **who** (the
  actor, as today), its **client and client version** (from MCP `clientInfo`, automatic), and the
  **model**, as the agent states it.
- **Why the model is stated, not detected:** MCP carries no model. `clientInfo` is an
  `Implementation` (`name`, `title`, `version`, `description`, `icons`, `websiteUrl`); sampling's
  `modelPreferences` and `CreateMessageResult.model` describe a model the *server* asks the client
  to run, not the model driving the tool calls (§2). So the agent declares it.
- **How it is stated:** over MCP, a new tool `set_model { model }`, once per session; `allmend mcp
  --model` (or `ALLMEND_MODEL`) sets a default for the server. Over the CLI, `--model` or
  `ALLMEND_MODEL` (the flag wins). `AGENTS.md` and the MCP guide ask for it. An agent that doesn't
  state it shows as "model not stated".
- **Scorecards:** grouped by agent (as now), by agent and model, or by agent, model and client
  version; each card names the model "as stated by the agent". In Insights' comparison and on each
  Agents card.
- **Undo is no rework:** lines an undo takes away no longer count as reworked; the undo already
  counts as undone (R-3.2.43).
- **Later, after sync:** scorecards shared within a team (on by default), and optionally published
  as "real world evals" by task type and complexity (§7). Nothing of that is built now.
- **Effort:** about 6 h over 5 steps (§6).

## Assumptions

Checked first: `discipline decisions search agent identity`, `… scorecard`, `… model` find the
scorecard decisions (2026-12-01-agent-scorecards-are-built-on-…, 2026-12-01-scorecards-keep-a-
lifecycle-table-…) and the people list; none settles the model. Each point below is a question in §Q,
built on its recommended answer and marked `(assumed 2026-12-02, not confirmed)` in the spec.

## Purpose fit

Section 0: agents work "with the same accountability (every change has an author …)" and "their own
identity". An agent's name says who was given the work; the model says what did it. The scorecards
(docs/proposals/agent-scorecards.md) exist so a person can choose which agent to give which work and
"see whether a new agent setup is doing better or worse"; without the model, a change of model under
the same agent name mixes two track records into one. Non-goals: none touched; the data stays in the
device-local history (never synced) until §7.

## 1. Current state

- **Actor** (R-3.3.8; crates/vault-core/src/history/actor.rs:15): `agent:<name>`, the name from `allmend
  mcp --as` (R-3.3.82) or the MCP client's `clientInfo.name` (R-3.3.41;
  crates/vault-mcp/src/server.rs `actor_for`). The client's `version` is received and dropped.
- **History record** (R-3.3.9; crates/vault-core/src/history/mod.rs `ChangeRecord`): `actor`, `op`,
  `path`, hashes, `undoes`, `restores`, `merged`, `merge`, `claim`; unknown fields are kept (`extra`),
  so an older reader keeps a newer field when it rewrites the log.
- **Write path** (crates/vault-core/src/vault/mod.rs `new_record`): every record gets the actor
  passed with the call; nothing else about the caller.
- **Presence** (R-3.3.83) keeps the client name per agent, device-local; not per change.
- **Scorecards** (R-3.2.42 to R-3.2.46; crates/vault-core/src/history/scorecard/mod.rs,
  crates/vault-core/src/session/scorecards.rs): per folded agent name only. Undo counts against the
  agent's change (undone) and, through the lines it removes, as rework too (`Scorecards::lines`).
- **Surfaces:** `vault_stats kind: agents` (R-3.3.109), `allmend stats agents` (R-3.3.110), the
  Agents card's track record and Insights' "Agents' track record" (R-3.6.132, R-3.6.133;
  app/src/shell/insights/Scorecards.tsx).

## 2. Requirements and sources

- **MCP has no model field** (checked 2026-12-02 against rmcp 3.11.0, which implements protocol
  revisions up to 2026-07-28: `Implementation` in rmcp's `model.rs`; and the MCP specification's
  `Implementation` and sampling schemas) **(verify against the specification text before
  release)**. In revision 2026-07-28 the client sends `clientInfo` with every request
  (`io.modelcontextprotocol/clientInfo` in `_meta`, SEP-2575) instead of once at `initialize`; rmcp's
  `RequestContext::client_info()` reads either, so we use it.
- **Models change under one agent name:** Claude Code's `/model`, Codex's profiles, a vendor's silent
  default change. So the model is stated per session and per write, not per agent.
- **Stated, not verified:** nothing checks a stated model; the UI says "as stated by the agent".

## 3. Design

### 3.1 The history record

A write whose actor is `agent:<name>` gets an optional `agent` object: `{"client": "claude-code",
"client_version": "2.1.3", "model": "claude-opus-4-5"}`, each part left out when unknown, the object
left out when all are (assumed shape, §Q1). Old records have none and read as "not stated"; an older
Allmend keeps the field when it rewrites the log (R-3.3.9 `extra`). Only writes through the write
path carry it: changes the watcher records (the app's `external`, `allmend watch --as`) stay without
client and model, since nothing told us who typed them (§Q4).

Text rules *(convention)*: each part trimmed, control characters replaced by a space, at most 128
bytes (cut on a character boundary); a stated model that is empty after trimming is refused
(`invalid_input`, exit 2).

### 3.2 Stating the model

- **MCP:** `set_model { model }`, read-only (it writes no file), answers `{model, client,
  client_version}`; it holds for the rest of the MCP session (stdio: the process; HTTP: the MCP
  session) and wins over `allmend mcp --model` / `ALLMEND_MODEL` (§Q2). The guide's first rule and
  the `work-on-task` prompt ask for it.
- **CLI:** a global `--model <model>`, else `ALLMEND_MODEL`; the flag wins. It is recorded on the
  writes of an agent (`--as agent:<name>`); a write as `cli` has no agent to describe.
- **Client and version:** from MCP `clientInfo` (`name`, `version`) on every call; the CLI has none.

### 3.3 Scorecards by model

The day counts and the lifecycle's events keep the agent's model, client and client version beside
its name (derived; the buckets are rebuilt, `BUCKETS_VERSION` 3). A taking belongs to the model of
the event that started it (its first claim, or its completion when unclaimed) (§Q3). Lines reworked
and changes undone count against the model that wrote them. Whether a change is "another actor's"
stays by agent name: the same agent under another model is the same actor.

`stats {kind: agents, by?, model?}`: `by` is `agent` (default, one row per agent, as now), `model`
(one row per agent and stated model) or `client` (per agent, model, client and client version);
`model` keeps only the work stated with that model. Each row gives `model`, `client`,
`client_version` (by its grouping) and `models` (the models stated in its work) and `model_unstated`
(some of its work stated none).

### 3.4 Surfaces

- **Insights** (People and agents tab, "Agents' track record"): a "Compare" choice (Agents / Agents
  and models / Agents, models and client versions); each row names its model ("claude-opus-4-5, as
  stated by the agent" or "Model not stated") and, by client, the client and version.
- **Agents card's track record:** one more sentence: "Model, as stated by the agent:
  claude-opus-4-5." / "Models, as stated by the agent: A and B." / "Model not stated." (with ", and
  not stated for some work" when mixed).
- **MCP / CLI:** `vault_stats {kind: agents, by, model}`; `allmend stats agents --by agent|model|client`.

## 4. Options considered

- **Model on the actor (`agent:claude@opus`)** — turned down: the actor is the identity claims,
  claim modes, `assign:me`, undo permissions and the people list key on; a model change would make a
  new agent and break all of them.
- **Model as an argument on every write tool** — turned down: 20 tools grow an argument agents
  forget; one call per session is enough.
- **Model only on `claim_task`** — turned down: agents also write without claiming (capture, notes).
- **Detecting the model** (user agent strings, token formats) — not possible over MCP (§2).
- **A per-request `_meta` key (`app.allmend/model`)** — first kept for later ("when stateless HTTP
  clients appear"). They had appeared already: rmcp 3.11 serves clients of protocol 2026-07-28
  statelessly, so on `allmend-server` a `set_model` was lost with the request (review question
  vault-mcp#1). Now added (assumed 2026-12-02, not confirmed): the key is the model of its request
  and wins over `set_model`; and without a session `allmend-server` keeps the stated model per
  agent token until that token's next `set_model`. Turned down there: refusing `set_model` without
  a session (agents would lose the model for nothing), and advertising only the session-ful
  protocol versions (holds the server back on an old protocol). SPEC R-3.3.112.

## 5. Tests and verification

- Core: the record with and without `agent` round-trips; an old line without it reads; a property
  test over arbitrary parts; the write path records the details for an agent only, never for a
  watcher's observation; the text rules.
- Scorecards: days, rework and undo by model; a taking takes the model of its first claim; an undo's
  removed lines are no rework (regression); session grouping by agent / model / client, the `model`
  filter, `models` and `model_unstated`.
- MCP: `set_model` answers and records on later writes with the client's name and version; not
  stated; `--model` default; `set_model` wins over it; invalid model refused.
- CLI: `--model`, `ALLMEND_MODEL`, the flag over the variable, nothing recorded without `--as`;
  `stats agents --by model`.
- App (vitest): the model sentence, "Model not stated", the Compare choice and the row's model.
- Desktop e2e (scorecards.e2e.ts): an agent's `allmend done … --model` shows its model on the card
  and in Insights.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Proposal, decision, spec (R-3.3.111 to R-3.3.114, R-3.2.47, R-3.6.134, R-3.10.49) | 1 h |
| 2 | Core: record field, write path, text rules, tests | 1 h |
| 3 | Scorecards by model, undo not rework, session grouping, tests | 1.5 h |
| 4 | MCP `set_model`, client details, `--model`/`ALLMEND_MODEL`, guide and AGENTS.md, CLI `--by` | 1.5 h |
| 5 | App: Compare choice, model sentence and row label in 12 locales, vitest, e2e | 1 h |

## 7. Later (after sync): shared scorecards and "real world evals"

Not built now. Sketch, for when app sync exists (docs/proposals/app-sync.md):

- **Within a team** (on by default): each member's device already counts its own history; the sync
  server collects the derived counts per vault (never the history itself, which stays device-local,
  R-3.3.9) so every member sees the team's scorecards, by agent and model.
- **Publicly** (off by default, opt-in per vault by its owner): anonymised aggregates sent to a
  public dataset, "real world evals" of how models and agents do by task type and complexity.

Open questions for then:

1. **What is published?** (a) per (model, client, task type, complexity bucket): counts and rates
   only (taken, finished, handed back, reopened, undone, reworked, questions, claim-to-done
   percentiles), never titles, paths, tags or text *(recommended)*; (b) also per-task rows without
   text; (c) also the vault's tags as task types.
2. **Anonymisation:** (a) no vault, person or agent names; agent names replaced by their client;
   counts below 5 suppressed; time to the week; a random per-vault id that rotates *(recommended)*;
   (b) differential privacy noise on every count; (c) only k-anonymous buckets across vaults.
3. **Task type:** (a) a small fixed taxonomy the person maps their projects or tags to (code, writing,
   research, triage, ops) *(recommended)*; (b) inferred from the text by a model (sends text
   somewhere); (c) the vault's own tags as they are.
4. **Complexity:** (a) size measures from what history knows: subtasks, notes and files touched,
   lines changed, claim-to-done time and waiting time, questions asked; bucketed small / medium /
   large *(recommended)*; plus (b) an optional person's rating (1–3) when closing or reviewing a
   task; (c) the agent's own estimate.
5. **Consent and control:** who may turn sharing on (the vault owner), what each member sees before
   it is sent, and how to withdraw (and delete what was sent).
6. **Integrity:** stated models are not verified; how to keep a public dataset honest (signed
   clients, outlier checks, per-vault weighting).

## Q. Questions for the user

1. **The record's shape.** Options: (a) an optional `agent` object `{client, client_version, model}`
   on agent writes *(recommended)*; (b) three flat fields; (c) a separate device-local file keyed by
   change id.
2. **How an agent states its model over MCP.** Options: (a) a `set_model` tool once per session,
   which wins over the server's `--model` default *(recommended)*; (b) an optional `model` on
   `claim_task`; (c) both.
3. **Which model a taking counts for when the model changes mid-task.** Options: (a) the model of the
   claim (or the unclaimed completion) that started it *(recommended)*; (b) the model that finished
   it; (c) split it.
4. **Watcher-recorded edits.** Options: (a) no client or model, as nothing states them
   *(recommended)*; (b) `allmend watch --model` states one for the edits it records.
5. **Model names.** Options: (a) grouped exactly as stated (trimmed) *(recommended)*; (b) letter case
   ignored; (c) mapped to a known list of models.
6. **Undo and rework** (answered: "your recommendation", 2026-12-02): lines an undo removes are no
   rework; the undo counts as undone.

## Q-a. Answers

- §Q6: "your recommendation" (product owner, 2026-12-02): an undo's lines are not rework.
- The design (who, client and version, model stated by the agent; results in Insights; sharing after
  sync): "I agree. Scorecards are useless without a model." (product owner, 2026-12-01).
- §Q1–5: not yet answered; built on (a), assumed 2026-12-02, not confirmed.

## Built

Steps 1–5 built on 2026-12-02 (SPEC R-3.2.43, R-3.2.47, R-3.3.9, R-3.3.42, R-3.3.109, R-3.3.111 to
R-3.3.114, R-3.6.134, R-3.10.49). Conventions taken during the build, so they can be revisited:

- `set_model` is marked read-only and is offered to read-only servers too (it writes no file).
- The `work-on-task` prompt is unchanged (its English text is also the app's "Give this to an agent"
  prompt); the guide (version 21) and the server's instructions ask for `set_model`.
- The model only splits an agent's numbers: per agent the rows add up to the numbers without
  models (a property test pins it). A row per model is named "<agent>, <model>" and sorted by that
  name, so "model not stated" sorts by its words.
- A client's name keeps its spaces in the record (`Claude Code`); the actor made from it
  (R-3.3.41) still replaces them with `-`.
- `vault_stats` takes a `model` filter; the CLI has none (its `--model` states the model) and the
  app offers the grouping only.
