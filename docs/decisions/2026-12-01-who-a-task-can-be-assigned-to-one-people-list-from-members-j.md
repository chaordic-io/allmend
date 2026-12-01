---
title: 'Who a task can be assigned to: one people list from members.json, agents and handles in use'
date: 2026-12-01
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, agents, format]   # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.2", "3.3", "3.6", "3.7", "3.10"] # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/vault/members_tests.rs, crates/vault-core/src/session/tests/people_list.rs, crates/vault-core/src/capture/tests.rs, crates/vault-mcp/tests/mcp.rs, crates/vault-cli/tests/cli.rs, app/src/test/e2e/people.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-01: "One more thing, in the current build (no cloud): the identity part
is a bit sketchy: to give an agent access, I need to assign (as a string) "agent:claude" for
instance. It would make same if rather than names we can add free form, names come from a list,
either synced from the sync server, or in case of offline, added "collaborators". When connecting
an agent, we should name it (with a default, such as "agent:claude"), which turns up in the
assignments dropdown, and autocompletes if we free-form assign. Does this make sense?"

Then, the same day, on where the list lives:
- "what makes sense for both local only, as well as synced from sync server, but available
  offline? I suspect .toml?"
- "I think the list of collaborators, if using sync server, should be synced on connection every
  time, so old users get cleaned up."
- "So probably a members.json whether local only or synced?"

docs/proposals/people-and-agents-list.md was written from these; the owner answered all its
questions with "take your recommendations." (2026-12-01).

## Decision

- **One list per vault of whom a task can be assigned to** (`Session::people()`, R-3.10.45): the
  vault's people, its agents (the same set the Agents page knows) and every handle in use on no
  list, as written. The task detail's Assignees field (a combobox that autocompletes, R-3.6.122),
  quick capture's `@` picker, the "Assigned to" filter's labels, `allmend people` (R-3.3.105) and
  MCP `list_people` (R-3.3.106) all read it. The task format is unchanged: `@assign(sam)`,
  `@assign(agent:claude)`.
- **§Q1 (a), the owner's own direction:** one `members.json` shape. A local-only vault keeps its
  collaborators in `.allmend/members.json`, a vault file only vault-core writes, which travels with
  the vault (a format addition: docs/spec/01 "Layout" and "Members", R-3.1.82). A vault on a sync
  server keeps a device cache `.allmend/local/sync/members.json`, replaced in full from the server
  (written by app sync), never a vault file. Membership never goes into vault files.
- **§Q2 (a):** no lint warning for an assignee on no list. Lint reports only an unreadable
  `members.json`, entries it skips, and the file in a synced vault (R-3.1.84).
- **§Q3 (a):** a typed assignee isn't checked against the list. In a local vault an unknown name
  offers "Add “Lee” as a collaborator" and still assigns; any valid handle offers "Assign @lee"; in
  a synced vault "Assign @lee anyway (not a member)".
- **§Q4 (a):** the member cache is replaced in full at every connection and sync (app sync's
  step); a synced vault offers its members and agents, not local collaborators; leftover
  collaborators are listed in Settings with Remove, never dropped silently; on first connection
  they are offered once (app sync's step).
- **§Q5 (a):** tasks assigned to someone who is no member keep `@assign(handle)` and show
  "@sam (former member)"; the filter lists them.
- **§Q6 (a):** a collaborator's display name is editable, the handle isn't; removing one leaves
  tasks untouched.
- **§Q7 (a):** Connect writes `[agents.<name>]` with `label` set to the agent app's name (none for
  "Another agent"), through `register_agent` (R-3.10.46, R-3.6.124); an existing table is left as
  it is.
- **§Q8 (a):** no local "Me" now.
- **§Q9 (a):** members show by handle until accounts have a display name (phase 4).
- **§Q10 (a):** `list_people` is read-only; agents can't add people through MCP.
- Handles follow the server's member rule (R-3.8.9) so a collaborator's can become a member's
  unchanged (R-3.1.83).
- The capture bug found on the way is fixed: `@agent:<name>` in quick capture assigns the agent
  (R-3.7.9).

## Alternatives turned down

- `[people.<handle>]` tables in `config.toml` (the first draft, from "I suspect .toml"): replaced
  by the owner's "So probably a members.json"; it mixes people into settings and gives a synced
  vault two shapes.
- One vault file for both local and synced vaults: puts membership into vault files on a server
  (the CLAUDE.md hard rule) and looks like access control while being none.
- One per-device location for both: a local vault's collaborators wouldn't reach other devices or
  its agents.
- A note (`People.md`): free-form, easy to break, and a second parser of a convention.
- A strict select of known people only (§Q3 (c)): the owner asked for free-form assignment that
  autocompletes, and agents write any handle.
- Rewriting every `@assign(old)` on a handle change (§Q6 (b)) or keeping aliases (§Q6 (c)).
- A lint warning or info note for unknown assignees (§Q2 (b), (c)).
- Writing only `claim = "assigned"` on Connect (§Q7 (b)) or nothing (§Q7 (c)).
- A per-device "This is me" (§Q8 (b)), or a `me` mark in the file (§Q8 (c)).
- An account display name now (§Q9 (b)) or the email's local part (§Q9 (c)).
- An `add_person` MCP tool (§Q10 (b)).

## Conventions taken during the build

See the proposal's "Built" section. The user-visible ones beyond the questions are marked
`(assumed 2026-12-01, not confirmed)` in the spec: the picker opens on a click and lists everyone;
"Start a new list" moves a damaged file aside as `.allmend/members.json.damaged-<UTC time>`;
removing the last leftover in a synced vault removes the file; Connect records the agent as soon as
the setup is shown; the CLI's text output wording.
