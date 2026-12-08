---
title: An open protocol for agent tasks — claims, blockers, the decision handoff, Outcomes and attribution, with Allmend as the reference implementation
status: proposal             # proposal | accepted | building | built | dropped
date: 2026-11-29
area: [agents, format]
decisions: []                # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. Statements about laws, standards or third-party behaviour cite a source; those marked
> **(verify)** must be checked against the primary source before the step that implements them, and
> legal points marked *(verify with counsel)* need a lawyer's review before publication. The spec and
> `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Given this is becoming a workspace for humans and agents to share, in a familiar format.. Are there
any adjacent products/ideas we could build to further emphasise/show AI expertise?" (product owner,
2026-11-29). Of the ideas offered, the third was an open protocol for agent tasks: claims,
`@blocked-by`, the question-as-task handoff, Outcome and attribution, published the way AGENTS.md
is, with Allmend as the reference implementation and a conformance suite. The suggestion was to do
it around the first release. Answer: "I think this makes all the sense in the world, write up the
proposals." (product owner, 2026-11-29)

## Summary

- **What:** a short public specification of how people and agents share tasks in plain markdown
  files: the task line and its tokens, claims, blockers, the decision handoff with its Outcome, the
  work log, and attribution. It has two bindings for doing these operations safely: MCP tools and a
  command line. Allmend is the reference implementation. A conformance suite, built from tests that
  already exist, lets any tool prove it follows the protocol.
- **Why:** Allmend works with any agent: you bring your own (docs/SPEC.md section 0). A protocol
  others can implement makes that checkable and shows it in public. Every agent that reads the protocol is an agent that works in Allmend. The
  expertise shown is the hard part: an atomic claim, blocked as a derived state, an answer an agent
  reads back in one call, and writes that never lose text.
- **Small by design:** it specifies only the coordination layer (about a dozen rules), not
  Allmend's whole format. Projects, recurrence, queries and sync stay Allmend's own and may become
  optional profiles later.
- **Conformance levels:** *Reader* (parses tasks and their state), *File agent* (edits the files and
  follows the write rules), *Host* (offers the operations, with the atomic claim). Each level has
  its fixtures.
- **Licence** *(verify with counsel)*: the text under **CC-BY-4.0** and the schemas and conformance
  suite under **Apache-2.0**, while Allmend's code stays AGPL-3.0-or-later. A permissive protocol
  can be adopted by anyone, including proprietary tools; the code stays protected. MCP itself is
  licensed this way **(verify)**.
- **Name:** a neutral name without "Allmend" (recommended: *Commons Task Protocol*), so other tools
  can adopt it without promoting us. "Reference implementation: Allmend" carries the brand
  (§3.7, §Q1).
- **Versioning:** `0.x` drafts until the spec's open assumptions on these rules are confirmed, then
  `1.0`. Minor versions only add, major versions may break. A vault says which version it follows in
  its `AGENTS.md` block.
- **Governance:** led by the product owner, in public, with changes proposed as issues and accepted
  only with a conformance test. Moving it to a foundation is a later question (§Q7).
- **Effort:** about 15 h over 7 steps, around the first release (§6).

## Assumptions

None are written into the spec. Everything this proposal doesn't settle is a question in §Q.
Checked first: `discipline decisions search` for "protocol", "open standard" and "conformance" finds
nothing decided on this. The licence decision
(docs/decisions/2026-11-28-client-and-sync-server-are-agpl-3-0-open-source-the-gateway-.md) covers
the code and its contributor licence agreement, not a separate specification. Its CLA lets the
copyright holder license parts differently, which this proposal relies on.

## Purpose fit

Section 0: "Agents are first-class collaborators … you bring your own … and they work on the same
files with the same operations as people … with the same accountability … the same safety net". A
published protocol turns that sentence into something an agent maker can implement and a user can
check. It serves the success measure "an agent session … leaves the vault `allmend lint`-clean": a
documented, tested set of write rules is what makes a session clean, whichever agent runs it.

Non-goals: **Obsidian compatibility** is not implied. The protocol is our format's coordination
layer, and other tools adopt it; we don't adopt theirs. It does not define **permissions finer than
a vault**: it has no roles at all, which stay with the host (membership, roles and tokens live only
on the server, CLAUDE.md). It is unrelated to **E2EE**.

## 1. Current state

Everything the protocol would specify is built and specified, with tests:

- **The task line** (docs/spec/01-vault-format.md "Tasks", "Metadata tokens", "IDs", "Structure"):
  `- [ ]`/`[x]`/`[-]`, `@key(value)` tokens, unknown tokens kept, `@id(t-…)` never changed or copied,
  description lines (R-3.1.20), `@status` (R-3.1.65), `@assign` as a set (R-3.2.33).
- **Blockers:** `@blocked-by(<id>)`, a set; blocked is a state derived from it, never a status;
  missing and cyclic blockers (R-3.1.70;
  docs/decisions/2026-11-29-blocked-is-a-state-worked-out-from-blocked-by-never-a-status.md).
- **The Outcome:** a description line `Outcome: <text>`, with fixed placement and a read-back check
  (R-3.1.71).
- **Claims:** one compare-and-swap under the write lock, the claim status, modes (`assigned`,
  `unassigned`), instances, release, stale as a derived display state, refusal reasons (R-3.3.79;
  docs/decisions/2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h.md,
  docs/decisions/2026-11-29-a-claim-is-one-compare-and-swap-re-checked-under-the-lock-an.md).
- **The decision handoff and reading answers:** `complete_task.outcome`, `get_task`'s
  `blocked_by[].outcome/ticked/notes` (R-3.3.80); in the app R-3.6.71; in the session's shapes
  R-3.10.31.
- **Overwrite safety:** re-read before writing, write only what changed, overwrite detection and
  Restore (R-3.3.81, R-3.6.72, R-3.10.32).
- **Attribution:** actors `user:`, `device:`, `agent:<name>`, `app`, `cli`, `system`, `external`
  (R-3.3.8). A history record per change with `actor`, before and after hashes, and a claim note
  (R-3.3.9). `allmend mcp --as agent:<name>` (R-3.3.82). Attribution of direct edits through
  `allmend watch --as` (R-3.3.13; docs/spec/03-agents-mcp-cli.md "Attribution").
- **The bindings:** the MCP tools `query_tasks`, `get_task`, `create_task`, `update_task`
  (`add_blocked_by`/`remove_blocked_by`), `claim_task`, `release_task`, `complete_task`
  (docs/spec/03-agents-mcp-cli.md "Tools"), and the CLI `allmend claim`, `release`, `next --for
  [--claim]`, `done --outcome`, `edit --blocked-by/--unblock` (R-3.3.78–R-3.3.80).
- **The guide that already says all of this to agents:** `AGENTS.md`'s managed block, versioned
  (R-3.3.71, R-3.3.72), "Working with people" (crates/vault-core/src/vault/guide.rs:88; version 12,
  :18). It is the protocol written as instructions. The protocol is the same content written as
  rules.
- **Tests to build the suite from:**
  - format golden files (crates/vault-core/tests/format/golden/, 11 vaults; golden.rs) and the
    round-trip properties (crates/vault-core/tests/format/props.rs);
  - claims across processes, including "processes racing for one task, one wins"
    (crates/vault-cli/tests/claims.rs:99, :242) and through the server (:372);
  - session claim cases (crates/vault-core/src/session/tests/claims.rs) and the claim op
    (crates/vault-core/src/ops/claim.rs:337);
  - MCP tool behaviour (crates/vault-mcp/tests/mcp.rs, crates/vault-cli/tests/mcp_stdio.rs);
  - guide refresh and version (guide.rs tests at :443–:584).

What is missing: the rules written for implementers rather than for our code, a version for the
rules as a set, fixtures any implementation can run, a licence for the text, a name and a home.

**Not yet fit to freeze (2026-11-29):** several of these rules were assumed in the spec: the
cancelled blocker, missing blockers, cycles, the Outcome's shape, `force`, release rules, claims
under renames. A `1.0` must not freeze an assumption, so the protocol stayed `0.x` until they were
confirmed (§3.4, §Q3). The owner confirmed them all on 2026-12-08; when to freeze is still the
owner's call.

## 2. Requirements and sources

- **AGENTS.md** is an open format for instructions to coding agents, released by OpenAI in August
  2025 and contributed to the Linux Foundation's Agentic AI Foundation (AAIF) at its founding on
  2025-12-09, together with MCP (Anthropic) and goose (Block) **(verify:
  https://www.linuxfoundation.org/press/linux-foundation-announces-the-formation-of-the-agentic-ai-foundation;
  https://agents.md)**. Allmend already writes a managed block into `AGENTS.md` (R-3.3.71). The
  protocol doesn't compete with AGENTS.md. It is what such a file can point at for tasks.
- **MCP's licensing:** code and specification contributions are under Apache-2.0, other
  documentation under CC-BY-4.0, with no copyright assignment, and the project is a Series of LF
  Projects, LLC **(verify: https://modelcontextprotocol.io/community/policies)**. This is the
  precedent for §3.6.
- **Licences:** CC-BY-4.0 allows copying and adapting with attribution, and grants no patent rights
  **(verify: https://creativecommons.org/licenses/by/4.0/legalcode, section 2(b)(2))**. Apache-2.0
  includes an express patent licence from contributors **(verify:
  https://www.apache.org/licenses/LICENSE-2.0, section 3)**. AGPL-3.0 section 13 obliges anyone who
  offers a modified version over a network to offer its source **(verify:
  https://www.gnu.org/licenses/agpl-3.0.html)**. Whether an independent implementation of a
  specification is a derivative work of its text is a legal question *(verify with counsel)*.
- **Requirement keywords:** BCP 14 (RFC 2119 and RFC 8174) for MUST, SHOULD and MAY **(verify:
  https://www.rfc-editor.org/info/bcp14)**.
- **Adjacent tools that keep tasks for agents in files** (possible adopters; none specifies claims
  or a decision handoff as far as known): Backlog.md, markdown task files in a Git repository, MIT,
  with MCP and AGENTS.md set-up **(verify: https://github.com/MrLesk/Backlog.md)**; Beads, an issue
  tracker for coding agents kept in the repository **(verify: https://github.com/steveyegge/beads)**;
  todo.txt, a plain-text task format **(verify: https://github.com/todotxt/todo.txt)**.
- **Trademarks:** a protocol name should be checked in the EUIPO, Swiss IGE (Swissreg) and USPTO
  registers in classes 9 and 42 before it is published, as was done for Allmend
  (docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md) *(verify with counsel)*.

## 3. Design

### 3.1 What is specified

The document has five parts. Each rule has an ID (`CTP-<part>.<n>`) and cites the Allmend rule it
comes from, so the two never drift *(convention)*.

1. **Files** (normative for every level):
   - A task is a markdown list item with `[ ]`, `[x]` or `[-]`. Tokens are `@key(value)` at the end
     of the line. Keys are case-sensitive. Unknown tokens MUST be kept.
   - The core tokens: `@id`, `@assign` (a set; `agent:<name>` for agents), `@status` (an open task's
     in-between state, from the vault's list), `@blocked-by` (a set), `@done`. Other tokens
     (`@due`, `@p`, `@every`, `@project`) are listed as Allmend extensions, with the rule that an
     implementation that doesn't know them keeps them.
   - `@id` MUST NOT be changed, removed or copied to another task.
   - Description lines, subtasks, `Outcome: <text>` (one line, first one counts), the `Log:`
     convention and, once docs/proposals/context-packs.md is built, the `Context:` list.
   - Which configuration it reads: the list of statuses and the claim status. In Allmend these are
     in `.allmend/config.toml`. The protocol names them abstractly, with Allmend's file as the
     reference binding.
2. **State** (derived, never written): open, done, cancelled; *blocked* while any `@blocked-by`
   resolves to an open task; missing blockers block nothing; *held* (a claim); *stale* (held and
   unchanged for the stale time). Resolution of ids is per vault.
3. **Coordination semantics:**
   - **Claim:** an atomic compare-and-swap that sets the claim status and adds the claimant to
     `@assign` only if nobody else holds the task, within the claimant's mode. The same identity and
     instance claiming again is a no-op. Refusal reasons: `held`, `done`, `cancelled`, `blocked`,
     `has_status`, `not_assigned`, `assigned_to_others`. A Host MUST make the claim atomic across
     processes on one folder, and across devices when it has a server (R-3.4.30).
   - **Release:** removes the claim status and only the assignee the claim added.
   - **Decision handoff:** to ask a person, create a task assigned to them with the question as the
     description and the options as subtasks (ending in `Other: …`), and mark your own task
     `@blocked-by` it. The person completes it with an Outcome. The asking agent reads the answer
     (the Outcome, the ticked options, the linked notes) before it goes on.
   - **Completing a task others wait on** SHOULD give its Outcome.
   - **State versus content:** an agent changes state (claim, status, assign, complete) through a
     Host's operations when a Host is available. It edits content (title, description, notes)
     directly if it likes. It re-reads a file immediately before writing it and writes only the
     lines it changes.
4. **Attribution:** every write has an actor named as R-3.3.8 says. A Host MUST keep a change log
   with at least `id`, `time`, `actor`, `op`, `path`, before and after content hashes, and the claim
   note for claims. JSON Lines as in R-3.3.9 is the RECOMMENDED exchange form, so logs can be
   compared and moved between tools. An agent that edits files directly SHOULD run under an
   attribution mechanism (Allmend's `watch --as`) or say who it is some other way the Host records.
5. **Operations** (for Hosts), defined abstractly with JSON Schemas, then bound twice:
   - **MCP binding:** the tool names and shapes of docs/spec/03 for `query_tasks` (the `is:blocked`
     and `assign:` filters), `get_task` (with `blocked_by` answers and `blocks`), `create_task`,
     `update_task` (blockers), `claim_task`, `release_task`, `complete_task` (`outcome`), and the
     `claim_refused` error with its `data`.
   - **CLI binding:** `claim`, `release`, `next --for [--claim]`, `done --outcome`, `edit
     --blocked-by/--unblock`, `show --json`, with exit codes (7 for a refused claim, R-3.3.53).
     Optional: a Host may offer only one binding.

Out of scope for the protocol: the query language beyond the two filters above, projects,
recurrence, sync, roles and tokens, the history file's location, and the app.

### 3.2 Conformance levels

| Level | Who | Must pass |
|---|---|---|
| **Reader** | a viewer, an indexer, a dashboard | the file fixtures (parse each task's tokens, description, Outcome, derived state) |
| **File agent** | an agent or editor that edits the files | Reader, plus the write fixtures (keep unknown tokens and `@id`, write only changed lines, place an Outcome as specified) |
| **Host** | an app, a CLI or an MCP server that offers the operations | File agent, plus the operation fixtures through one binding, and the race test (N processes claiming one task, exactly one wins) |

A tool may say "Commons Task Protocol 0.3, Host level, MCP binding" only for a version and level
whose suite it passes (§3.7).

### 3.3 The conformance suite

- **Language-neutral fixtures**, extracted from Allmend's existing tests (§1):
  `fixtures/<level>/<case>/` with `before/` (a small vault), `op.json` (for writes and operations),
  `after/` (the expected files, byte for byte) and `expect.json` (the expected result or refusal
  reason, and derived states) *(convention)*.
- **A runner** (Rust binary, Apache-2.0) drives an implementation through an adapter: the CLI
  binding (a command template) or the MCP binding (stdio command). For Readers, the implementation
  prints the parsed tasks as JSON in a documented shape.
- **One source** (E2): Allmend's own test suite runs the same fixtures through `allmend` and
  `allmend mcp`, so the reference implementation can't drift from the suite. A rule change in
  SPEC.md that the protocol covers changes the fixture in the same change.
- **Size, first cut:** about 60 cases: 20 Reader, 15 File agent, 25 Host (claims and refusals,
  release, blockers, Outcome placement, `get_task` answers), plus the race test with 8 processes.

### 3.4 Versioning

- `MAJOR.MINOR`. A minor version only adds (a new token, a new optional field, a new refusal reason
  that a client can treat as a generic refusal). A major version may change or remove rules.
- Because unknown tokens and fields MUST be kept and ignored (§3.1), a 1.0 reader keeps everything
  a 1.1 writer adds.
- A vault says which version it follows in its `AGENTS.md` managed block: a line
  `<!-- ctp-version 0.3 -->` beside `allmend:guide-version`, and a sentence in the block's text
  linking the spec. The guide version and the protocol version are independent. A table in the
  spec maps them *(convention)*.
- **0.x until the spec's assumptions on covered rules are confirmed** (§1). Each 0.x may break, and
  says what changed.

### 3.5 How other tools adopt it

- **Agents** need nothing new: they read `AGENTS.md`, which links the protocol, and use MCP. The
  protocol page has a 20-line "for agents" summary that any agent maker can put in their system
  prompt.
- **Task tools that keep markdown** (Backlog.md, editors, todo apps): implement the Reader and File
  agent levels, then optionally offer the operations (Host).
- **MCP servers for other task backends** (an issue tracker, a hosted to-do app): implement the MCP
  binding over their own storage. The file part then applies to their export only. The spec names
  this "operations-only Host" *(convention)*.
- **Help we give:** the suite and runner, the JSON Schemas, a short implementers' guide, and a list
  of implementations that passed (self-reported, with the suite version). A permissively licensed
  parser library is a later option (§Q6), because `vault-core` is AGPL.

### 3.6 Licence *(verify with counsel)*

- **The specification text:** CC-BY-4.0. **The JSON Schemas, fixtures and runner:** Apache-2.0.
  **Allmend's code,** including the reference implementation: unchanged, AGPL-3.0-or-later
  (docs/decisions/2026-11-28-client-and-sync-server-are-agpl-3-0-open-source-the-gateway-.md).
- **Why a specification benefits from a permissive licence:**
  - *Adoption is its only purpose.* Implementers copy its normative text into their docs, its
    schemas into their code and its fixtures into their CI. A copyleft licence on any of these makes
    a proprietary tool's lawyers say no, and the protocol is only worth something if tools other
    than ours adopt it.
  - *Clarity about derivative works.* Under an AGPL text, an implementer would have to ask whether
    their implementation derives from it (a legal question, *(verify with counsel)*). A permissive
    licence removes the question.
  - *Patents.* Apache-2.0 on the schemas and suite gives contributors' patent licence. CC-BY-4.0
    gives none, so a short patent non-assertion statement for the specification, or the Open Web
    Foundation Agreement 1.0, should be considered **(verify: https://www.openwebfoundation.org/the-agreements/the-owf-1-0-agreements-granted-claims/owfa-1-0)**
    *(verify with counsel)*.
  - *Precedent.* MCP is under Apache-2.0 (code and specification) and CC-BY-4.0 (documentation)
    **(verify, §2)**, and OpenAPI is under Apache-2.0 **(verify: https://github.com/OAI/OpenAPI-Specification/blob/main/LICENSE)**.
  - *What stays protected:* the code. Another tool can implement the protocol, but not take
    Allmend's app or server without AGPL's obligations. The name stays ours through the trademark
    (§3.7), not the licence.
- **Contributions** to the spec and suite go under the same CLA as the code, so the owner keeps the
  ability to relicense, for example to hand the protocol to a foundation *(verify with counsel)*.
- **Repository:** the spec in its own directory with its own `LICENSE` files, either in this
  repository or in a separate one (§Q5). Different licences in one repository are common, but each
  file must be clearly marked.

### 3.7 Name

A neutral name helps other tools adopt it, and the brand travels as "reference implementation:
Allmend". Candidates, each to be checked in the trademark registers (§2) and for collisions with
software names *(verify with counsel)*:

- **Commons Task Protocol (CTP)** *(recommended)*: echoes Allmend ("the commons") without the name.
  "Commons" is a common word, although "Creative Commons" is a registered mark in its own field.
  "CTP" also stands for other things (computer-to-plate printing), which is harmless in this
  context **(verify)**.
- **Shared Task Protocol (STP):** plain, but "STP" is the well-known Spanning Tree Protocol in
  networking.
- **Open Task Handoff:** names the distinctive part. "Handoff" alone is an Apple feature name, so
  the phrase must stay whole **(verify)**.
- **TASKS.md:** in the style of AGENTS.md and easy to remember. But it suggests one file, while the
  protocol covers many notes and operations, and other projects may already use the name
  **(verify)**.
- **Allmend Task Protocol:** the strongest brand link. Other tools are less likely to adopt another
  product's name, and the name would tie the spec to the product if the protocol later moved to a foundation.

**Trademark policy:** the name may be used freely to describe a tool that passes the suite at a
version and level. "Certified" or logo use needs a passing run published *(convention; verify with
counsel)*.

### 3.8 Governance

- **Now:** the product owner decides. The work happens in public: issues, a `CHANGES.md` per
  version, every normative change paired with a fixture.
- **Later** (§Q7): an advisory group of implementers once there are three or more outside, or a
  proposal to the AAIF, which hosts AGENTS.md and MCP **(verify its project intake process)**.

### 3.9 Where it is published

A page on allmend.app ("/protocol", the rendered spec with its version and level tables) and the
repository. The agent guide's managed block links it (guide version bump in the step that
publishes). The README and the pitch claim it only once it is published (CLAUDE.md "Claims match
the code").

## 4. Options considered

- **No protocol; the guide is enough:** costs nothing, but nobody can check conformance, and
  "agent-neutral" stays a claim. Turned down by the request.
- **Specify all of Allmend's format:** more complete, but large, and it would freeze things (query
  language, projects, recurrence) that are still changing. Turned down for the coordination layer
  first. Optional profiles may follow.
- **Operations only (an MCP profile), no file rules:** easy for hosted tools, but it loses what makes
  Allmend different: plain files that people, apps and agents edit directly. Turned down. The
  operations-only Host is a level within the protocol instead.
- **Propose it straight to a foundation:** more legitimacy, but slower, and the rules are still
  `0.x`. Deferred (§Q7).
- **AGPL for the text and suite:** consistent with the code, but it blocks adoption (§3.6). Turned
  down.
- **CC0 or the Unlicense for the text:** the most permissive, but no attribution, so "comes from
  Allmend" can be dropped. CC-BY-4.0 keeps the credit.
- **The suite in a scripting language:** quicker to write, but the existing tests are Rust, and one
  static binary runs everywhere. Turned down for a Rust runner.

## 5. Tests and verification

- **The suite tests itself against Allmend:** `make check` runs every fixture through `allmend`
  (CLI binding) and `allmend mcp` (MCP binding). Both must pass at every level.
- **Mutation check:** a fixture set that still passes when Allmend's claim is made non-atomic (a test
  build with the lock removed) is incomplete. The race fixture must fail then. This is run once per
  version and the result written into the step.
- **Spec–fixture link:** every `CTP-x.n` rule has at least one fixture, and every fixture names its
  rule. A check fails on either gap (like `discipline check` does for SPEC tests).
- **Spec–SPEC link:** every `CTP` rule cites an `R-` rule, and a check fails when the cited rule is
  removed or marked assumed (so `1.0` can't freeze an assumption).
- **Schemas:** the MCP tool list of `allmend mcp` validates against the published JSON Schemas (one
  source: generate the schemas from the tool definitions, E2).
- **Runner on three OSes:** Linux, macOS and Windows in CI (the race test uses OS file locks).
- **Outside check before publishing:** one external tool (Backlog.md is the most likely, §2) is
  tried against the Reader fixtures to see whether the fixture shape is usable. No commitment is
  asked of them.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 0 | Decisions (name, licence, repository, versioning, the §Q answers); trademark search for the chosen name; the assumptions on covered rules listed for the owner | 1 h |
| 1 | The specification text, 0.1: the five parts with `CTP-` rule IDs citing SPEC rules; BCP 14 wording; levels; "for agents" summary | 3 h |
| 2 | Fixtures extracted from the existing tests (format golden files, claims, blockers, Outcome, `get_task` answers); Allmend's tests run them | 3 h |
| 3 | The runner (Rust, Apache-2.0): CLI and MCP adapters, the race test, reports; on three OSes in CI | 3 h |
| 4 | JSON Schemas generated from the MCP tool definitions; the rule–fixture and rule–SPEC checks in the gate | 2 h |
| 5 | Publishing: LICENSE files, the CLA note, the protocol page, the guide's link and `ctp-version` line (guide version bump), README; mutation check | 1.5 h |
| 6 | Review loop over the new units, full gate | 1.5 h |

Total: about 15 h.

**Where it sits in the queue:** around the first release, after agents in the app (so the
`Context:` list and the activity work are settled) and with the publishing pass (licence files,
trademark checks and the CLA review happen there anyway; .agents/work/main.md "Order" 5). The
protocol is published as `0.1` with the code. `1.0` follows once the owner has confirmed the
assumptions it covers.

## Prior art

Asked for by the product owner on 2026-11-29 ("we should research if any existing efforts exist,
such that we do not jump the gun"). Researched on 2026-11-29 from the web. A source marked *read
2026-11-29* was read on that date at the URL given (the project's own spec, repository or
announcement). A point marked **(verify: …)** came from a search summary, a third party or a page
that didn't say it outright, and must be checked against the primary source before anything rests
on it. Our parts are abbreviated as **F** (the task line format in files), **C** (claims), **B**
(derived blocked state), **H** (the decision handoff), **O** (the Outcome), **A** (attribution) and
**S** (a conformance suite).

**This corrects §2.** §2 says that none of the adjacent tools "specifies claims or a decision
handoff as far as known". That holds for the decision handoff. It is wrong for claims: Beads,
TASKS.md, `.tasks` and Claude Code's agent teams all have one (below).

### P.1 Wire protocols between agents and clients (AAIF projects)

The Agentic AI Foundation (Linux Foundation) has hosted MCP, goose and AGENTS.md since its founding.
A2A joined it on 2026-08-17. On 2026-10-22/23 it added Agent Skills (Anthropic), Open Responses
(OpenAI), OpenEnv (Hugging Face) and OpenSandbox (Alibaba), so it has ten projects, among them
agentgateway and Agent Router (*read 2026-11-29*: https://aaif.io/blog/a2a-joins-aaif;
https://www.techzine.eu/news/applications/145242/agentic-ai-foundation-expands-with-four-open-source-projects/;
the project count and Agent Router **(verify: https://aaif.io/news/)**). None of the ten is a task
tracker or a coordination format for shared work items.

- **A2A (Agent2Agent).** Google published it in April 2025 and gave it to the Linux Foundation in
  June 2025. It moved to the AAIF on 2026-08-17. v1.0 came in March 2026. The licence is
  Apache-2.0 (*read 2026-11-29*: https://a2a-protocol.org/latest/specification/,
  https://github.com/a2aproject/A2A, https://aaif.io/blog/a2a-joins-aaif).
  - *What it covers:* one client agent delegates a task to one remote agent over HTTP/JSON-RPC or
    gRPC. A `Task` has `id`, `contextId`, `status` (`state`, `message`, `timestamp`), `artifacts`
    (the outputs), `history` and `metadata`. The states are `SUBMITTED`, `WORKING`,
    `INPUT_REQUIRED`, `AUTH_REQUIRED`, and the terminal `COMPLETED`, `FAILED`, `CANCELED` and
    `REJECTED`. Push notifications are webhooks. Extensions are identified by URI and declared in
    the Agent Card, and "anyone is able to define, publish, and implement an extension"
    (*read 2026-11-29*: https://a2a-protocol.org/latest/topics/extensions/).
  - *Overlap:* **F** none. **C** none: a task belongs to the remote agent that received it, and
    there is no assignee, lock or claim. **B** none: `referenceTaskIds` on a message gives context
    only and orders nothing. **H** partial: `INPUT_REQUIRED` is the remote agent pausing to ask its
    own client, inside one conversation. Our question is a separate, durable task assigned to a
    person that anyone can see. **O** partial: artifacts are a task's results, but they aren't a
    one-line decision. **A** partial: signed Agent Cards identify agents, but there is no change log
    of edits.
  - *Verdict: ALIGN.* A2A is a different layer: delegating work across organisations, not a shared
    list of work. Allmend could later offer an A2A agent that maps our derived states onto A2A's: a
    held task is `WORKING`, a task blocked by an open question task is `INPUT_REQUIRED`, done is
    `COMPLETED`, cancelled is `CANCELED`, and a refused claim is `REJECTED`. Our names shouldn't
    contradict theirs.
- **ACP (Agent Communication Protocol, IBM/BeeAI).** It is merged into A2A. Its README says "ACP is
  now part of A2A under the Linux Foundation!" and links a migration guide. The licence is
  Apache-2.0 (*read 2026-11-29*: https://raw.githubusercontent.com/i-am-bee/acp/main/README.md).
  The merger was announced in August 2025 **(verify:
  https://lfaidata.foundation/?p=7689)**.
  *Verdict:* nothing to adopt. It is covered by A2A.
- **"ACP" is also the Agent Client Protocol** of Zed and JetBrains: a protocol between an editor and
  a coding agent, governed by an interim Zed–JetBrains model with an RFD process **(verify:
  https://agentclientprotocol.com/community/governance)**. It has no shared tasks. It matters only
  for naming: three-letter agent-protocol acronyms collide (§3.7).
- **ANP (Agent Network Protocol).** A W3C *Community Group* draft (AI Agent Protocol CG, since May
  2025) about agent identity (DIDs), discovery and messaging on the open web. It is not a W3C
  standard **(verify: https://www.w3.org/groups/cg/agentprotocol)**. *Verdict:* no overlap with
  F–O. DIFFER, nothing to adopt.
- **MCP tasks.** These were an experimental core feature in revision 2025-11-25, with the statuses
  `working`, `input_required`, `completed`, `failed` and `cancelled`, plus a TTL, polling and
  `tasks/list` (*read 2026-11-29*:
  https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks). Revision
  2026-07-28 moved them into the official extension `io.modelcontextprotocol/tasks` (SEP-2663). It
  drops `tasks/result` and `tasks/list`, adds `tasks/update` for input in mid-flight, and lists
  "human approvals" as a use (*read 2026-11-29*:
  https://modelcontextprotocol.io/specification/2026-07-28/changelog.md,
  https://modelcontextprotocol.io/extensions/tasks/overview). The extension's licence is
  Apache-2.0. Its stage is unclear: the extensions page says "Beta, to Core", while the repository
  README calls the 2026-07-28 schema "Stable" **(verify:
  https://modelcontextprotocol.io/extensions/overview;
  https://github.com/modelcontextprotocol/ext-tasks)**.
  - *Overlap:* an MCP task is a **handle for one long-running request**, bound to its requestor and
    deleted after its TTL. It is not a work item that people and several agents share. There is no
    **F**, **C**, **B** or **A**. **H** is analogous (`input_required` with elicitations).
  - *Verdict: DIFFER on the concept, ALIGN on the words.* The word "task" now means two things to
    MCP users. Our spec must say that a protocol task is a work item, not an MCP task. If a
    `complete_task` call or a claim ever takes long, Allmend's server could return an MCP task
    handle for it.
- **MCP elicitation and sampling.** Elicitation is a server asking the *user of the current client*
  for structured input (form mode) or sending them to a URL (URL mode, added in 2025-11-25
  **(verify:
  https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation)**). In 2026-07-28,
  the multi round-trip request pattern (`InputRequiredResult`) carries it. Sampling is deprecated
  in that revision (*read 2026-11-29*: changelog above).
  - *Overlap:* **H** only. Elicitation is synchronous and needs that person to be at that client.
    Our handoff works when the person is elsewhere or answers days later, and it leaves a record in
    the vault.
  - *Verdict: ALIGN.* `claim_task` or `next` could *also* send an elicitation when the person is
    present. The question task stays the durable form.
- **MCP's extension framework** (2026-07-28). Third parties name extensions
  `{reversed-domain}/{name}`, for example `com.example/my-extension`. Extensions are opt-in, and
  official ones go through Experimental → Beta → Stable. Becoming Stable needs two interoperating
  implementations and a *conformance scenario* (*read 2026-11-29*:
  https://modelcontextprotocol.io/extensions/overview). This is the nearest existing home for our
  operations binding (§3.1 part 5). It is also the same idea as our conformance suite.
- **AGENTS.md.** Plain markdown instructions for coding agents ("a README for agents"), with no
  required fields or schema. The AAIF stewards it, and the site is © "AGENTS.md a Series of LF
  Projects, LLC". The site states no licence (*read 2026-11-29*: https://agents.md). It has nothing
  on tasks, claims or handoffs. *Verdict: ADOPT, as now.* It is the delivery channel: Allmend's
  managed block already writes our rules into it (R-3.3.71). Whether a "Working with tasks" section
  could become a recognised AGENTS.md convention is a question for that project, not something we
  can decide.
- **goose** (Block). It is an agent runtime, not a task format. No overlap.

### P.2 Trackers with agents as assignees (proprietary products)

- **Linear's agent platform.** Agents are app users. Assigning an issue to an agent sets it as
  `delegate`, and the human stays `assignee` ("keeps humans in ownership"). An Agent Session has the
  states `pending`, `active`, `awaitingInput`, `error`, `complete` and `stale`, which Linear derives
  from the activities the agent emits: `thought`, `action`, `elicitation`, `response` and `error`.
  A human answers with a `prompt` activity (*read 2026-11-29*:
  https://linear.app/developers/agents, https://linear.app/developers/agent-interaction).
  - *Overlap:* **C** partial (delegation, no compare-and-swap described). **H** close:
    elicitation is a question in the session, not a separate task. **A** yes: agents are actors.
    **F** none. It is proprietary and API-only.
  - *Verdict: ALIGN.* It is the strongest outside evidence for two of our choices. One is the
    distinction between delegate and owner, which our `assigned` mode expresses through `@assign`.
    The other is `stale` as a derived state, as in our R-3.3.79. A Linear adapter could map our
    question task onto `elicitation`.
- **Jira (Atlassian).** "Agents in Jira" has been generally available since May 2026. Rovo and
  third-party agents (for example GitHub Copilot) appear in the assignee field, can be triggered by
  @mention, a workflow transition or a board column, and every action an agent takes is logged on
  the work item **(verify:
  https://support.atlassian.com/jira-software-cloud/docs/collaborate-on-work-items-with-ai-agents/;
  https://www.atlassian.com/blog/announcements/ai-agents-in-jira)**. *Overlap:* **C** as
  assignment, **A**. *Verdict:* proprietary. Nothing to adopt, but it confirms the pattern of
  agents as assignees.
- **GitHub Copilot coding agent.** An issue is assigned to Copilot like any user (on the web, with
  `gh issue edit`, or through the GraphQL mutation `replaceActorsForAssignable`). The agent
  acknowledges with a reaction and opens a pull request for review **(verify:
  https://docs.github.com/en/copilot/using-github-copilot/coding-agent/using-copilot-to-work-on-an-issue)**.
  The current cloud-agent page doesn't cover attribution or asking for input (*read 2026-11-29*:
  https://docs.github.com/en/copilot/how-tos/use-copilot-agents/cloud-agent/create-a-pr).
  *Verdict:* proprietary. The pull request plays the part of the Outcome. Nothing to adopt.
- **Notion Custom Agents.** These are autonomous agents with their own permissions that track
  requests in databases and are triggered by @mention. Assigning tasks to agents through an
  Assignee property is a third-party recommendation, not a documented feature **(verify:
  https://www.notion.com/blog/introducing-custom-agents)**. *Verdict:* no specification to align
  with.

### P.3 File-based task tools for agents (closest to us)

- **Beads** (Steve Yegge). An issue tracker for coding agents, MIT licence. Its store is now Dolt:
  an embedded single writer by default, or a `dolt sql-server` for several writers. The
  `issues.jsonl` file is only an export, "not the source of truth". Dependencies are `blocks`,
  `related` and `parent-child`. `bd ready` lists tasks with no open blockers. `bd update <id>
  --claim` "atomically claim[s] a task (sets assignee + in_progress)". There is threaded messaging,
  and an audit trail (*read 2026-11-29*: https://github.com/steveyegge/beads, which now shows the
  `gastownhall/beads` repository **(verify that it moved)**).
  - *Overlap:* **C** yes (atomic, one mode). **B** yes (derived ready and blocked). **A** partial.
    **F** no: the files are a database, not markdown people edit. **H** and **O** no.
  - *Verdict: ALIGN.* It is independent evidence that atomic claims and derived blocked state are
    what agents need. Our `claim`/`next --claim` match `bd update --claim`/`bd ready --claim`. It is
    not a format we could adopt, because it isn't plain markdown.
- **Backlog.md.** One markdown file per task with YAML front matter, in a Git repository. It has
  dependencies ("what a task waits on and what waits on it"), acceptance criteria, a Definition of
  Done, an MCP server and AGENTS.md set-up. The licence is MIT, with about 7.5k stars. It has no
  claim or lock: its advice is one task per agent session (*read 2026-11-29*:
  https://github.com/MrLesk/Backlog.md).
  - *Overlap:* **F** different shape (a file per task, front matter, not task lines). **B** partial
    (it shows dependencies, and no derived blocked state is described). No **C**, **H**, **O** or
    **A**.
  - *Verdict:* a possible adopter of a Reader level (§3.5) rather than a competing standard.
- **TASKS.md** (`tasksmd/tasks.md`). A community spec positioned as "the companion to AGENTS.md",
  MIT licence, 7 stars. It has priority headings `## P0`–`## P3`, checkbox tasks, and metadata as
  bold bullets (`**ID**`, `**Blocked by**`, and `**Blocked**` with a free-text reason such as
  `needs-user-approval`). An agent claims a task by appending `(@agent-id)`, which is "best-effort"
  and racy. In a git-native backend, `tasks claim <id>` uses compare-and-swap on a git ref. There is
  a linter, and an MCP server `tasks-mcp` (`pick_task` returns `missing`, `already_claimed`,
  `blocked` or `ready`). Finished tasks are deleted, "git log is your history"
  (*read 2026-11-29*: https://github.com/tasksmd/tasks.md).
  - *Overlap:* **F** similar (markdown checkboxes), but the syntax is incompatible. **C** yes, with
    refusal reasons, like ours. **B** yes. **H** only as a free-text `Blocked` reason. No **O**.
    History lives in git, not in attribution.
  - *Verdict: DIFFER.* Deleting finished tasks contradicts our Outcome and read-back, which needs
    the done question task to stay. The name **TASKS.md is taken** (§3.7 option (c)).
- **`.tasks`** (agenttasks.dev, `@speekl/tasks`). "An open format for agent task state", spec v2,
  versioned apart from its CLI, MIT licence, 13 stars. A task is a directory with a `task.md`
  manifest. Its front matter has `status`, `priority`, `depends_on`, `assignee`, `claimed_by` and
  `claimed_session`, and the directory also holds `design.md`, `state.md` (where to resume) and
  `log.md`. A claim fails if the task is blocked or another live session holds it. Every write
  takes the tree's single lock, and "a crashed session's claim is taken over, not lost"
  (*read 2026-11-29*: https://agenttasks.dev/, https://github.com/speekl-official/tasks).
  - *Overlap:* **C** yes, close to ours, including sessions, which are like our instances. **B**
    yes. `log.md` is like our `Log:`. **A** partial. **F** different (a directory per task). **H**
    and **O** no.
  - *Verdict: ALIGN.* It is the effort closest to ours in spirit. It shows that "an open format for
    agent tasks" is already claimed by small projects. Contacting its author before publishing
    would be courteous, and it is a likely Reader/Host adopter.
- **todo.txt.** A one-line plain-text task format: `x` for done, `(A)` for priority, dates,
  `+project`, `@context`, and `key:value` extensions. It has no ids, dependencies or assignment.
  The repository is GPL-3.0, and whether that covers the format text is unclear (*read
  2026-11-29*: https://github.com/todotxt/todo.txt). *Verdict:* precedent for one-line tasks with
  extensible tokens, and for keeping unknown tokens. Nothing on coordination.
- **Taskwarrior.** Hooks (`on-add`, `on-modify`) receive and return each task as JSON on one line,
  and a non-zero exit refuses the change (*read 2026-11-29*: https://taskwarrior.org/docs/hooks/).
  `depends` and the TaskChampion sync server exist **(verify:
  https://taskwarrior.org/docs/)**. *Verdict:* precedent for a hook that refuses a write (our
  claim refusal) and for derived blocked state (`+BLOCKED`, **(verify)**). It doesn't use markdown
  and has no agent conventions.
- **Claude Code task lists and agent teams** (Anthropic). The `TaskCreate`/`TaskUpdate`/`TaskList`/
  `TaskGet` tools use the statuses `pending`, `in_progress`, `completed` and `deleted`. In
  *experimental* agent teams, a task "can also depend on other tasks and shows as blocked … until
  they're completed". Teammates "self-claim" "the next unassigned, unblocked task", and "task
  claiming uses file locking to prevent race conditions". Tasks are stored under
  `~/.claude/tasks/{team-name}/`. Hooks (`TaskCreated`, `TaskCompleted`) can refuse a change
  (*read 2026-11-29*: https://code.claude.com/docs/en/agent-teams,
  https://code.claude.com/docs/en/agent-sdk/todo-tracking.md). Sharing a list across sessions with
  `CLAUDE_CODE_TASK_LIST_ID` **(verify)** comes from third-party guides only.
  - *Overlap:* **C** yes (file lock). **B** yes (derived). **F** no (a private JSON store in the
    user's home, not the project's files). No **H**, **O** or human participants in the list.
  - *Verdict: ALIGN.* It is the same claim-and-blocked model inside one vendor's tool, and it isn't
    published as a format for others.
- **Seen but not assessed:** SLOP.md (a "v1.0 draft" envelope for handoffs between agents and
  human operators), the `.agents` protocol (scheduled `tasks/*/task.md`) and Open Task Relay
  **(verify: https://eclecticventures.net/slopmd/; https://dotagentsprotocol.com/)**. They are
  small, and none showed claims combined with a durable decision record.

### P.4 Human-in-the-loop in SDKs and UI protocols

- **AG-UI** (CopilotKit), a protocol between an agent and a front end. A run can end with
  `outcome: "interrupt"` and interrupts carrying `id`, `reason` (for example `human_approval`) and
  `payload`. A resume must answer every open interrupt. It is marked *draft* **(verify:
  https://docs.ag-ui.com/concepts/interrupts.md)**.
- **OpenAI Agents SDK.** A tool can set `needs_approval`, and a run pauses with `interruptions`. A
  `RunState` can be saved as JSON and resumed in another process after `approve`/`reject`
  (*read 2026-11-29*: https://openai.github.io/openai-agents-python/human_in_the_loop/). It is an
  SDK feature, not a protocol.
- *Overlap:* **H** only, and only as approve or reject of one step in one run. *Verdict: DIFFER.*
  Ours is a question with options, an Outcome text and links, answered asynchronously by any person
  in the shared files. Those are runtime mechanisms for one session.

### P.5 What this means

1. **Nothing existing covers the combination.** No effort found combines a format people edit
   directly (F), an atomic claim with modes, instances and refusal reasons (C), blocked as a
   derived state (B), a decision handoff to a person that stays on record with a one-line Outcome
   the agent reads back (H, O), a per-write actor log (A), and a conformance suite (S). The decision
   handoff with its Outcome appears nowhere as a written rule. It is the part that is genuinely
   new.
2. **The parts are converging without a standard.** Atomic claims plus derived blocked state appear
   independently in Beads, TASKS.md, `.tasks` and Claude Code. "Agent as assignee or delegate"
   appears in Linear, Jira and GitHub. Human input as an interrupted state appears in A2A
   (`INPUT_REQUIRED`), MCP (`input_required`), Linear (`awaitingInput`) and AG-UI (interrupt). That
   is evidence that our design is right. It also means that "an open protocol for agent tasks" is a
   crowded phrase: at least two small projects (TASKS.md and `.tasks`) already call themselves an
   open format for this, and neither has visible adoption beyond its author.
3. **The foundations work at a different layer.** A2A and MCP standardise the *wire* (delegating a
   request, operation handles, asking the person at the client). Neither standardises a *shared
   work list*, and the AAIF has no project for one. MCP's extension framework does give a
   recognised home for third-party operation sets, with conformance scenarios.
4. **Recommendation (the owner decides; it is not yet a numbered question):** don't launch a standalone "protocol" now.
   Instead:
   - (a) Publish the coordination rules as an *Allmend profile*. The file rules are delivered
     through the AGENTS.md managed block as now, and the operations as an MCP extension under our
     own prefix (for example `app.allmend/tasks`, following the MCP naming rule), with the
     conformance suite as that extension's conformance scenarios.
   - (b) Align the words: name the derived states so they map onto A2A and MCP (`input_required`
     for "blocked on an open question task", `rejected` for a refused claim), and say in the text
     that a protocol task is a work item, not an MCP task.
   - (c) Contact the TASKS.md and `.tasks` authors before publishing, to compare semantics.
   - (d) Revisit a neutral, standalone protocol, possibly proposed to the AAIF, once outside
     implementers ask for one.
5. **Consequences for §Q:**
   - **Name (§Q1):** TASKS.md is taken. "Protocol" over-claims for a profile. Three-letter
     acronyms collide (ACP means two things already, and CTP and STP are in use elsewhere). A
     profile can carry the brand ("Allmend task conventions"), and §3.7's argument for a neutral
     name only applies when we seek a standalone standard.
   - **Licence (§Q2):** Apache-2.0 is the norm in this space (A2A, MCP, the MCP tasks extension,
     ACP). The small file formats are MIT. Recommendation (a), Apache-2.0 for schemas and suite
     with CC-BY-4.0 text, stays consistent with that.
   - **Scope (§Q4):** a profile scoped to F, C, B, H, O and A, with the operations as an MCP
     extension, is option (a) of §Q4 with a different home for part 5.
   - **Governance (§Q7):** an MCP extension under our prefix stays ours. Moving toward the AAIF
     would mean the MCP extension track (Experimental → Beta → Stable, which needs two
     interoperating implementations) rather than a new foundation project.

## Q. Questions for the user

1. **Name:** Options: (a) Commons Task Protocol *(recommended: neutral, echoes "Allmend", after a
   trademark search)*; (b) Open Task Handoff; (c) TASKS.md; (d) Allmend Task Protocol (strongest
   brand link, weaker adoption).
2. **Licence:** Options: (a) text CC-BY-4.0, schemas and suite Apache-2.0, plus a patent
   non-assertion for the text, after counsel's review *(recommended: as MCP does, open to every
   implementer)*; (b) everything Apache-2.0; (c) everything AGPL-3.0-or-later like the code (blocks
   proprietary adopters).
3. **When to call it 1.0:** Options: (a) publish 0.1 with the first release, 1.0 once the
   assumptions it covers are confirmed *(recommended: nothing frozen that you haven't decided)*;
   (b) publish 1.0 at the first release; (c) publish nothing until 1.0.
4. **Scope of 0.1:** Options: (a) the coordination layer only: task line, core tokens, blockers,
   claims, the decision handoff, Outcome, attribution *(recommended)*; (b) also projects, due dates
   and recurrence as an optional profile; (c) operations only (MCP).
5. **Where the spec lives:** Options: (a) a separate public repository with its own licence and
   issues, the fixtures mirrored into this one by a script and checked in the gate *(recommended:
   clear licensing, outsiders open issues without touching the app)*; (b) a `protocol/` folder in
   this repository; (c) only on the website.
6. **A permissive parser library** so others can adopt quickly: Options: (a) not now; decide when a
   second implementation asks for one *(recommended: the suite is the adoption tool; a library is a
   second implementation to maintain)*; (b) a small Apache-2.0 crate for the Reader level (needs the
   CLA to relicense that code).
7. **Governance later:** Options: (a) owner-led until three outside implementations exist, then an
   advisory group *(recommended)*; (b) propose it to the AAIF early; (c) owner-led for good.

## Q-a. Answers

<!-- Filled in when the user answers, with their words and the date. -->

## Built

<!-- Conventions taken during the build, so they can be revisited. -->

**Deferred (2026-11-29):** product owner: "I think open-agent task protocol can wait. Also, we should
research if any existing efforts exist, such that we do not jump the gun." Not built before the
first release; a prior-art review comes first (see "Prior art").

**Backlog (2026-11-29):** product owner: "It might be worth deferring the writing of it until we have
battle-tested our approach with real users. It's a candidate for it, but can probably go quite far
down the backlog." Agreed. Picked up only when (1) real users have used the conventions long enough
that they've stopped changing, and (2) someone outside (an agent maker, a tool reading vaults) asks
for it. Until then, a design note only: name task states and MCP tools so they map onto A2A and MCP
(see "Prior art").
