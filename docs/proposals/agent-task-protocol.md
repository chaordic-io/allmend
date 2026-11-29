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
- **Why:** Allmend's position is agent-neutral (business-model.md "Positioning": providers won't
  build bring-your-own-agent). A protocol others can implement makes that position checkable and
  shows it in public. Every agent that reads the protocol is an agent that works in Allmend. The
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
- **Name:** a neutral name without "Allmend" (recommended: *Commons Task Protocol*), so competitors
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

**Not yet fit to freeze:** several of these rules carry `(assumed 2026-11-29, not confirmed)` in the
spec: the cancelled blocker, missing blockers, cycles, the Outcome's shape, `force`, release rules,
claims under renames (`discipline assumptions`). A `1.0` must not freeze an assumption, so the
protocol stays `0.x` until they are confirmed (§3.4, §Q3).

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
  - *What stays protected:* the code. A competitor can implement the protocol, but not take
    Allmend's app or server without AGPL's obligations. The name stays ours through the trademark
    (§3.7), not the licence.
- **Contributions** to the spec and suite go under the same CLA as the code, so the owner keeps the
  ability to relicense, for example to hand the protocol to a foundation *(verify with counsel)*.
- **Repository:** the spec in its own directory with its own `LICENSE` files, either in this
  repository or in a separate one (§Q5). Different licences in one repository are common, but each
  file must be clearly marked.

### 3.7 Name

A neutral name helps competitors adopt it, and the brand travels as "reference implementation:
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
- **Allmend Task Protocol:** the strongest brand link. Competitors are less likely to adopt a rival's
  name, and the name would tie the spec to the product if the protocol later moved to a foundation.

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
