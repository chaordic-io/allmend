---
title: People and agents list — one list of whom a task can be assigned to, from members, collaborators and connected agents
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-01
area: [ux, agents]
decisions: [2026-12-01-who-a-task-can-be-assigned-to-one-people-list-from-members-j.md, 2026-12-01-person-handles-share-one-case-table-with-the-server-a-remote.md] # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"One more thing, in the current build (no cloud): the identity part is a bit sketchy: to give an
agent access, I need to assign (as a string) "agent:claude" for instance.

It would make same if rather than names we can add free form, names come from a list, either synced
from the sync server, or in case of offline, added "collaborators". When connecting an agent, we
should name it (with a default, such as "agent:claude"), which turns up in the assignments
dropdown, and autocompletes if we free-form assign.

Does this make sense?" (product owner, 2026-12-01)

The main session answered yes and recommended one list of people and agents per vault that every
assign control uses. The owner then shaped where the list lives, in three messages on the same day:

- "what makes sense for both local only, as well as synced from sync server, but available
  offline? I suspect .toml?" (product owner, 2026-12-01)
- "I think the list of collaborators, if using sync server, should be synced on connection every
  time, so old users get cleaned up." (product owner, 2026-12-01)
- "So probably a members.json whether local only or synced?" (product owner, 2026-12-01)

The last message replaced a first draft that kept collaborators as `[people.<handle>]` tables in
`config.toml`. This proposal is built on it: one `members.json` shape, in the vault for a
local-only vault and in the device's sync cache for a vault on a server (§3.1). §Q1–§Q4 restate the
owner's direction as recommended answers, so the owner can confirm them in one go.

## Summary

- **One list per vault: the people and agents a task can be assigned to.** The core works it out
  from four sources: the people in `members.json`, the agents in `config.toml`'s `[agents.<name>]`
  (unchanged), the handles already used in `@assign(…)`, and the agents history or presence knows.
  Every assign control reads it: the task detail's Assignees field, the "Assigned to" filter and
  quick capture's `@` picker. The CLI and MCP list it too, so an agent knows whom it can hand work to.
- **One file shape, two places** (owner, 2026-12-01). A local-only vault keeps its collaborators in
  `.allmend/members.json`. This is a vault file, so it travels with git, Syncthing or a copied
  folder, and only vault-core writes it. A vault on a sync server keeps a device cache at
  `.allmend/local/sync/members.json`. The cache is replaced in full from the server at every
  connection and sync, so people removed on the server drop off the list (owner, 2026-12-01).
  Membership never goes into a vault file (CLAUDE.md).
- **Connecting an agent names it and records it.** The Connect dialog already has a name field with
  a default per agent app (`claude`, `codex`, …). The agent is now also written as
  `[agents.<name>]` in `config.toml` at once, so it shows up in the list before its first run. The
  Connect dialog does not record the agent today (§1).
- **Assigning is a combobox that autocompletes.** It shows "Sam Meier" or "Claude Code (agent)" and
  writes `@assign(sam)` or `@assign(agent:claude)`. **The task format is unchanged.** In a local
  vault, a name on no list offers "Add “lee” as a collaborator" and still assigns. A handle on no
  list (for example one an agent wrote) still works and shows as written.
- **Handles follow the server's rule** (R-3.8.9: 1–32 of `a-z 0-9 - _`, starting with a letter or
  digit), so a collaborator's handle can become a member's handle unchanged. Display names follow
  the agent label rule (1–64 characters, one line).
- **A bug found on the way:** quick capture can't assign an agent. `@agent:claude` stays in the
  title, because the capture grammar refuses `:` in a handle. The `@` picker offers agents, so
  picking one breaks the task. Step 1 fixes it with a regression test (§1).
- **No format change for tasks.** There is one format change for the vault: a new vault file,
  `.allmend/members.json`. It is listed in 01's layout and needs a decision (§Q1).
- **About 7.5 h in seven steps** (§6). Queue place: next, before insights. The server-member half
  needs app sync (docs/proposals/app-sync.md). Until then only collaborators and agents exist, and
  that half is one extra step on app sync's plan (§3.7).

## Assumptions

None is taken silently. Every point that the request, the owner's three follow-ups, the spec and
the decisions leave open, and that a user would see, is a question in §Q with a recommended answer.

Checked first (`discipline decisions search` for assign, handle, people, collaborator, member,
identity). Nothing turns this down. The proposal is bound by these:
- docs/decisions/2026-11-30-agent-names-and-colours-are-edited-in-config-toml-in-place-t.md:
  agents stay in `config.toml`, edited through `toml_edit` in vault-core.
- docs/decisions/2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h.md: an
  agent's `claim` mode lives in its table, which is one reason agents don't move to
  `members.json`.
- docs/decisions/2026-11-28-web-links-in-task-titles-open-through-a-shell-command-the-me.md: the
  member's role is already cached in the device's sync state, `.allmend/local/sync/`. The member
  cache joins it there.
- docs/proposals/app-sync.md §3.6 and §Q7: signed in, the app's person is the member's handle. Its
  §3.7 convention keeps members' emails out of `.allmend/local/` because agents read that folder.
  This proposal follows that and caches no emails.
- docs/proposals/agent-collaboration.md "Summary" 1: assignees are identities, and a person and an
  agent are assigned alike.
- R-3.2.33: "Linking handles to a shared vault's members and agent tokens comes with sharing". This
  proposal does the linking for members and leaves agent tokens to phase 4 (§3.7).

## Purpose fit

Section 0 of docs/SPEC.md says people delegate to an agent "as to a colleague (assign a task, …)".
Today that means typing `agent:claude` by hand into a free-text field (the owner's "sketchy"). The
desktop app is the MVP, and handing work to an agent is the core of the pitch
(docs/decisions/2026-11-30-the-pitch-a-shared-workspace-that-works-the-way-you-already-.md). A
picker that lists the agents you connected and the people you work with removes a typo-prone step
from every hand-over. Nothing moves out of the files: assignments stay `@assign(…)` tokens, agents
stay in `config.toml`, and a local vault's collaborators are a vault file that agents can read.
Membership stays on the server, as the hard rule says.

No non-goal is touched. Permissions stay per vault (a collaborator is a label and grants no
access, §3.1). There is no hosted directory of people.

## 1. Current state

**Assignees are free text, listed from what is in use.**
- `Session::list_assignees` (crates/vault-core/src/session/mod.rs:808) returns every handle on any
  task, sorted, each once (R-3.2.33). Nobody can be offered before they have been assigned once.
- The format: `@assign(handle)` is repeatable, and its value must be non-empty (R-3.1.18 via
  R-3.1.16; 01's token table, docs/spec/01-vault-format.md:165). Merges treat it as a set
  (R-3.4.7). An agent is `agent:<name>` (R-3.2.33). Any non-empty value without a closing `)` is
  accepted.
- Queries: `assign:<handle>` (case-insensitive), `assign:me`, `assign:none` (R-3.2.13).
  `assign:me` is the caller's handle: an MCP agent's `agent:<name>` (R-3.3.41). The local app has
  none (R-3.6.68), so it offers no "Me" and "Take this" assigns nobody (R-3.6.70).
- Task detail (R-3.6.17): app/src/shell/tasks/TaskFields.tsx:317 loads `listAssignees`, and
  :417–447 shows a text input with a native `<datalist>`. So it already autocompletes, but only
  handles in use, shown raw (`agent:claude`), with no display names.
- "Assigned to" filter (R-3.6.68): app/src/shell/tasks/AssignFilter.tsx is a native `<select>`
  over `listAssignees`, where an agent shows as "<name> (agent)". It shows no labels from
  `config.toml`.
- Capture `@` picker (R-3.6.18, R-3.7.9): app/src/shell/CaptureField.tsx:140–141 filters
  `listAssignees` by prefix, and app/src/shell/capture.ts:30 maps `@` to it.

**Bug: capture can't assign an agent.** `assign` in crates/vault-core/src/capture/mod.rs:1069 takes
only `[A-Za-z0-9_.-]` after `@`. Checked with the built CLI:
`allmend add "Draft shortlist @agent:claude @sam"` writes
`- [ ] Draft shortlist @agent:claude @assign(sam) …`, so the agent stays in the title. The app's `@`
picker offers `agent:claude` (it is in `listAssignees`) and inserts `@agent:claude`, which then
doesn't assign. The MCP `capture` tool has the same gap.

**Agents.**
- `Session::list_agents` (crates/vault-core/src/session/agents.rs:75) builds the agent cards from
  four sources: `[agents.<name>]` tables, `agent:` assignees, history and this device's presence.
  Names are folded for case (R-3.3.88, R-3.10.33). `AgentSummary`
  (crates/vault-core/src/session/api.rs:1993) carries `name`, `label`, `color`, `configured`,
  presence and task lists. It is the Agents page's data (`app/src/shell/agents/`,
  `SharedAgents.tsx:25`).
- `config.toml`'s `[agents.<name>]` takes `claim`, `label` and `color` (01:40–55; R-3.3.79,
  R-3.3.88). Names are checked as actor names: no whitespace or control characters, at most 128
  bytes (crates/vault-core/src/history/actor.rs:138; `agents_key`,
  crates/vault-core/src/vault/config.rs:793).
- `Session::set_agent` (agents.rs:241) → `edit_agent` (config.rs:875) makes a minimal `toml_edit`
  edit, recorded in history, as a compare-and-swap. **A table the edit leaves empty is removed**
  (config.rs:945). So "record an agent with nothing set" isn't possible with today's op (§3.5).

**Connect** (R-3.6.75–R-3.6.78).
- The dialog has the agent's name field. Its default is the row's `default_agent`
  (app/src/shell/views/ConnectDialog.tsx:513; app/src-tauri/src/connect/targets.rs:192 and the
  other rows: `claude`, `copilot`, `codex`, `gemini`, `claude-desktop`, `cursor`, `openclaw`,
  `hermes`, `goose`). `AGENT_PREFIX = "agent:"` is shown before it (ConnectDialog.tsx:19).
- The name is checked by `check_agent` (app/src-tauri/src/connect/engine.rs:386) and passed as
  `--as agent:<name>` to `allmend mcp`.
- What Connect changed is recorded in `connections.json` in the app's config folder, never in a
  vault (R-3.6.77).
- **Nothing writes the agent into the vault.** There is no `set_agent` call in the connect engine
  or the dialog (grep: `core_set_agent` is only registered in app/src-tauri/src/lib.rs:81 and used
  by the Agents page). The agent shows up only after its first run (presence, this device only),
  first change (history) or first assignment.

**Server handles** (docs/spec/05-server.md:106 "Handles"; R-3.8.9).
- Each member has a vault-local handle, 1–32 of `a-z 0-9 - _`, starting with a letter or digit,
  unique in the vault (`memberships.handle`, crates/allmend-server/migrations/0001_accounts.sql:37,
  `UNIQUE (vault_id, handle)`; crates/allmend-server/src/handle.rs:12). "In local-only vaults
  handles are just text."
- **The server has no display name for a user**: a member is `{user_id, email, handle, role,
  joined_at}` (crates/allmend-server/src/db/members.rs:14). So members show by handle until accounts
  get a name (§Q9).
- Agent tokens have names of 1–64 of `A-Z a-z 0-9 . - _` (R-3.8.7). These are a different alphabet
  from local agent names.

**The `.allmend/` folder** (01 "Layout", docs/spec/01-vault-format.md:9–21).
- `config.toml` is synced. `local/` is "NOT synced: index, sync state, caches, the write lock".
- Sync takes every file the watcher records: not `.allmend/local/`, and not hidden files outside
  `.allmend/` (`is_synced`, crates/vault-core/src/sync/client.rs:213; R-3.4.22). So a new
  `.allmend/members.json` would sync, and `.allmend/local/sync/members.json` would not.
- A file that is not a note is merged whole: the later edit wins and the losing copy is kept beside
  it (R-3.4.15).
- The sync state already caches the member's role (R-3.4.21).

**Missing.**
- There is no way to list someone before their first assignment.
- No display names for people.
- No server members.
- The agents you connected don't show until they act.
- The CLI and MCP have no "whom can I assign" call. Agents guess handles from `query_tasks` hits.

## 2. Requirements and sources

- **WAI-ARIA 1.2 combobox pattern** (W3C, "Combobox Pattern", APG,
  https://www.w3.org/WAI/ARIA/apg/patterns/combobox/) **(verify)**. The required parts:
  - an input with `role="combobox"`, `aria-expanded`, `aria-controls` pointing at a `listbox`, and
    `aria-autocomplete="list"`;
  - `aria-activedescendant` for the highlighted option, with DOM focus staying in the input;
  - Down and Up move, Enter accepts, Escape closes (and clears on a second press), and Alt+Down
    opens.
  The Blockers search field (R-3.6.69) already follows this pattern, and the new control reuses it.
- **Server handle rule:** R-3.8.9, crates/allmend-server/src/handle.rs:12. This is our own
  contract, with nothing third-party to verify.
- **Membership never in vault files:** CLAUDE.md "The markdown files are the source of truth … The
  one exception, and a hard rule: membership, roles and tokens live only on the server and never in
  vault files". The same rule is in 05-server.md "Security notes".
- **No personal data in logs** (CLAUDE.md, E9): handles and display names are personal data and stay
  out of logs, traces and metric labels.

## 3. Design

### 3.1 Where the list comes from (owner, 2026-12-01)

The list has one file shape for people and two places, chosen by whether the vault has a remote:

| Vault | People come from | Written by | Travels |
|---|---|---|---|
| Local-only (no `remote` set) | `.allmend/members.json` (a vault file) | vault-core, when a person adds, renames or removes a collaborator | with the vault: git, Syncthing, a copied folder, an archive |
| On a sync server | `.allmend/local/sync/members.json` (a device cache) | the sync client, replaced in full from `GET /vaults/{id}/members` at every connection and every sync round | never: each device fetches its own; read offline as of the last connection |

The same file shape is used in both places:

```json
{
  "version": 1,
  "members": [
    { "handle": "lee", "name": "Lee Chen", "kind": "person" },
    { "handle": "sam", "name": "Sam Meier", "kind": "person", "role": "editor" }
  ]
}
```

The fields:
- `handle`: R-3.8.9's rule (§3.3).
- `name`: optional, the display name (one line, 1–64 characters, no spaces around it, no control
  characters: the agent label rule, `valid_agent_label`, config.rs:168).
- `kind`: `person` for now. In the cache it can later be `agent` for the vault's agent tokens once
  phase 4 lists them; the local file holds people only.
- `role`: only in the cache (`owner`, `editor`, `viewer`), as the server reports it.

What this means in each place:
- **In the local file, a person is a label, not access.** It grants nothing, and nothing reads it
  for permissions. Settings says so in one line (§3.6).
- **The cache holds handles and roles only, no emails.** This follows app-sync §3.7's convention:
  agents read `.allmend/local/`. A display name joins once the server has one (§Q9).
- **The local file is written canonically** *(convention)*: entries sorted by handle, one entry per
  line, two-space indent, a trailing newline. A change touches only its own line, so two devices
  editing it through git or Syncthing merge line by line. A change that changes nothing writes
  nothing. The write is a compare-and-swap under the vault's write lock, recorded in history as the
  caller's change (the app: `app`; the CLI: `cli` or `--as`). This mirrors `set_agent`
  (R-3.3.88). Unknown fields, at the top and in each entry, are kept on write, as `connections.json`
  does (R-3.6.77).
- **Reading is forgiving** *(convention)*:
  - A missing file is an empty list.
  - A file that isn't valid JSON of this shape leaves the people list empty and is reported by lint
    and in Settings ("The collaborators file can't be read: …"). The core never saves over it until
    a person chooses "Start a new list", which moves it aside as
    `members.json.damaged-<UTC time>`, as `connections.json` does.
  - An entry with an invalid handle is skipped and reported. One with an invalid `name` shows its
    handle.

**Agents stay in `config.toml`** (`[agents.<name>]`, unchanged), because they carry settings
(`claim`, `label`, `color`) and are edited there already (decision
2026-11-30-agent-names-and-colours-are-edited-in-config-toml-in-place-t).

**A vault on a server never has a `.allmend/members.json`** *(convention, follows the membership
rule)*:
- When a local vault is first connected to a server (`allmend remote set`, or the app's sign-in
  from app sync), the core reads the file and offers its people once as invites. Invites come with
  phase 4 sharing. Until then the offer is "Keep as a list to invite later" or "Remove".
- The file is then retired: the core removes it after the person's choice, recorded in history and
  restorable from it. It is never dropped silently (§Q4).
- In a vault with a remote, the core refuses to write the file (`invalid`: "This vault is on a sync
  server: its people are its members.").
- A file that arrives anyway (an older version, a hand edit, another device that hadn't connected
  yet) is listed in Settings as leftover collaborators with **Remove** and, once sharing exists,
  **Invite**. It is never deleted silently, because the core never drops file content without a
  person's choice.

### 3.2 The one list: `Session::people()`

A new read in vault-core *(convention: name and shape)*:

```rust
pub struct Person {
    pub vault: String,
    pub handle: String,            // as written in @assign: "sam", "agent:claude"
    pub name: Option<String>,      // display name: members.json `name` or [agents.x] `label`
    pub kind: PersonKind,          // Person | Agent
    pub sources: Vec<PersonSource>,// Member | Collaborator | AgentConfig | InUse | History | Presence
    pub role: Option<String>,      // a member's role, from the cache
    pub former: bool,              // synced vault: a person handle in use that no member has (§3.4)
    pub color: Option<AgentColor>, // agents only, as AgentSummary
    pub open_tasks: usize,         // open tasks assigned to it, for ordering and the CLI
}
pub fn people(&self) -> Result<Vec<Person>, ApiError>;
```

How the list is built:
- **People:**
  - local-only vault: the collaborators from `.allmend/members.json`;
  - vault with a remote: the members from the cache.
  - A collaborator whose handle a member has is one entry, the member
    (`sources: [Member, Collaborator]`), and Settings lists it under "leftover" (§3.1).
- **Agents:** the same names `list_agents` finds (config, assignees, history, presence; folded for
  case, spelled as R-3.3.88 says). One private helper serves both, so the two lists can't disagree.
  Agents are always offered, local or synced. A synced vault's agents also come from
  `config.toml`, which syncs.
- **Handles in use** that are on no list keep showing, as written (`sources: [InUse]`). In a synced
  vault a person handle among them is `former: true` (§3.4).
- **Matching** folds case as `assign:` does (R-3.2.13). Person handles are lower case by rule, and
  an assignment written `@assign(Sam)` by hand matches `sam`.
- **Order** *(convention)*: people by display name (else handle), then agents by display name, then
  handles in use only. Each group uses the locale's collation, done in the app with `Intl.Collator`;
  the core's order is a stable fallback by handle. The combobox puts matches that start with the
  typed text first.
- `list_assignees` stays (the "Assigned to" filter and R-3.2.33 use it). It is the `InUse` part of
  `people()`. The detail field, the capture picker, the CLI and MCP move to `people()`.

### 3.3 Handle rules *(R-3.8.9 for people; agent names unchanged)*

- **A collaborator's handle** is 1–32 of `a-z 0-9 - _`, starting with a letter or digit: R-3.8.9,
  so it can become a member's handle unchanged.
  - It is lower case only. The add form lowers what is typed and shows the handle it will write
    before saving ("Will be assigned as @lee-chen").
  - It is never one of the format's token keys (`due`, `p`, `assign`, …), because capture reads
    `@due` as a token (R-3.7.9).
  - It is unique in the file. Agents can't clash, because their handle is `agent:<name>`.
- **The default handle** comes from the display name: lower case, accents removed (NFKD, then ASCII
  only), and every run of other characters becomes one `-`, cut at 28. Then `-2`, `-3`, … while
  taken. This is the server's `from_email` reduction applied to a name. "Lee Chen" → `lee-chen`,
  "Zoë" → `zoe`.
- **Agent names** keep today's rule (actor names, config.rs:793). Connect's check is unchanged
  (`check_agent`).
- **A shared rule module.** The server's `Handle` stays in `allmend-server`, which vault-core can't
  depend on. vault-core gets its own `PersonHandle` with the same rule, and a test runs both against
  the same table of cases (and a proptest that both accept the same strings), so the two can't drift
  (E2).

### 3.4 Members after sync (owner, 2026-12-01)

The owner's direction ("synced on connection every time, so old users get cleaned up") gives these
rules:
- **The member cache is replaced in full, never merged or appended.** This happens at sign-in, at
  every sync round's start (beside the role request of R-3.4.21), and on "Sync now". A member
  removed on the server is gone from the list at the next connection. Offline, the list is as of
  the last connection, and Settings says when that was ("Members as of 1 Dec, 10:00").
- **Offered for assignment in a synced vault:** the members, then the agents. Local collaborators
  are for local-only vaults (§3.1).
- **Tasks still assigned to a removed member keep their token.** Text is never rewritten behind
  people's backs. The handle shows as "<handle> (former member)" in chips, the detail field and the
  filter. The "Assigned to" filter lists it, so its tasks can be found and reassigned. A person
  handle that no member has is shown this way, whether it once was a member or was typed by an
  agent. Without a history of members the two can't be told apart (§Q5 asks about the wording).
- **The handle the app's person has** in a synced vault is the member's own handle (app-sync §Q7),
  so "Me" works there. Local vaults: §Q8.

### 3.5 Ops and writes

The local collaborators file (vault-core only; refused in a vault with a remote):
- `add_person { handle?, name }`: the handle defaults from the name (§3.3). It returns the handle
  written.
- `set_person { handle, name }`: changes the display name only (§Q6).
- `remove_person { handle }`: removes the entry. Tasks keep `@assign(handle)` (§Q6).
- `retire_members_file { keep: bool }`: the step when a vault is first connected (§3.1).

Each is a minimal write of `.allmend/members.json` (one entry's line), compare-and-swap, recorded
in history, and checked with `rev` like `edit_note`. Errors are `invalid` with `field` (`handle` or
`name`) or `conflict`. The app words them itself (decision
2026-11-28-core-refusals-the-app-words-itself-carry-a-refusal-kind-besi).

Agents:
- `register_agent { name, label? }`: creates `[agents.<name>]` if it is missing, with `label` when
  given. Otherwise it writes the table with `claim = "assigned"` (the default, written out), so the
  table isn't empty and isn't removed (config.rs:945; §Q7).
- An existing table is left as it is: a second Connect of the same name changes nothing.
- It is the same minimal `toml_edit` path as `set_agent`.
- Disconnect and Forget don't remove the table *(convention)*. Tasks may still be assigned to the
  agent, and its history is still there. "Remove from the list" on the Agents page removes the
  table (a `set_agent` that clears every key), and the agent still shows while tasks or history
  name it.

### 3.6 The app

**The assignee combobox**, one component (`AssigneePicker`) used by:
- the task detail's Assignees field, in place of the `<datalist>` at TaskFields.tsx:417–447;
- the capture `@` picker (CaptureField.tsx:140), which keeps its in-text picker but lists
  `people()` with names;
- "Give this to an agent" (R-3.6.85), which uses it filtered to agents.

What it does:
- **The options:**
  - Each shows the display name and, quieter, the handle: "Sam Meier · @sam". An agent shows its
    mark on its colour, as on the Agents page, and "Claude Code (agent) · @agent:claude". A former
    member shows "@sam (former member)".
  - Matching takes each word typed against the display name and the handle, ignoring case and
    accents, as the project picker does (R-3.7.15).
  - Already-assigned people are left out.
- **An unknown name:**
  - In a local vault, the last option is "Add “Lee” as a collaborator". It adds the collaborator
    (handle from §3.3, shown in the option: "Add “Lee” as a collaborator (@lee)") and assigns.
  - A text that is already a valid handle offers "Assign @lee" as well, which assigns without
    adding.
  - In a synced vault, the last option is "Assign @lee anyway (not a member)" (§Q3).
  - A value the format can't hold (empty, or with a `)`) offers nothing.
- **Accessibility:** the keys and roles from §2. Each option's accessible name includes "agent" or
  "former member" as text, so the agent mark is never the only cue (R-3.6.82).
- **Where it writes:** a pick writes through `update_task` (`add` `assign`) exactly as today, and
  capture inserts `@handle`.

**The "Assigned to" filter** (AssignFilter.tsx) stays a native select, which is fine for a short
fixed list. Its options get display names: "Sam Meier", "Claude Code (agent)" and
"@old (former member)". It still lists handles in use, as R-3.6.68 says, because a filter for
someone with no tasks shows an empty list *(convention)*.

**Settings → People**, per vault, after Settings → Agents:
- **Local vault:**
  - The list of collaborators, each with its handle, an "Edit name" action and "Remove" (removing
    asks first and says how many open tasks are assigned to them; their tasks keep the
    assignment).
  - "Add a collaborator" (name, then the handle filled in and editable).
  - One line: "Collaborators are names to assign tasks to. They don't get access to this vault."
- **Synced vault:**
  - The members, read-only, with their roles, and "Members as of <time>".
  - Then "Not members" for leftover collaborators (§3.1), each with Remove and, once sharing
    exists, Invite.
- **The web build:**
  - Local vaults are not on the web today (R-3.6.78's note), so this section shows members only
    once the web syncs.
  - Collaborator edits use the same core ops through the WASM bindings, so they work the day the
    web opens folder vaults.

**Connect** (R-3.6.75–R-3.6.78):
- The name field stays, with its default from the row.
- The field's hint says what it becomes: "Tasks assigned to @agent:claude go to this agent".
- If the name is already an agent in this vault, the hint says "Already in this vault's list: its
  tasks and history carry over." That is a rule, not an error: two apps may share one agent's
  identity on purpose.
- **The write:** when the dialog completes (Connect done, the sandbox setup shown, or Copy setup's
  "Done"), the app calls `register_agent { name, label: <the row's product name> }` (§Q7). The
  agent is then in the picker and on the Agents page at once.
- A failed write is said in the dialog and doesn't undo the connection.

### 3.7 With app sync and later

- **This step adds to app sync's plan** (docs/proposals/app-sync.md, about 1 h):
  - the sync client writes `.allmend/local/sync/members.json` from `GET /vaults/{id}/members` at
    each round's start, as an atomic replace, keeping the last list when the request fails
    (offline, or an agent token: R-3.4.21's rule for the role);
  - `retire_members_file` is called on first connection;
  - the CLI's `allmend remote set` and `clone` do the same.
- **Until app sync is built**, the app and CLI see only collaborators and agents. The CLI already
  syncs (R-3.4.x). Its `sync` writes the cache too, so a CLI-synced vault gets members in the CLI
  first (and in the app, because it reads the same cache).
- **Agent tokens** as list entries (`kind: agent` in the cache) come with phase 4 sharing. Local
  agents stay as they are.
- **No server changes are needed.** `GET /vaults/{id}/members` exists. A display name for accounts
  is §Q9.

### 3.8 CLI, MCP and the agent guide

**CLI:**
- `allmend people [--json] [--vault]` prints one line per entry: the handle, the display name, the
  kind and where it comes from ("collaborator", "member, editor", "agent", "in use only", "former
  member"), and its open-task count. `--json` gives `people()`'s shape.
- `allmend people add <name> [--handle h] [--as agent:<n>]`, `allmend people rename <handle>
  <name>` and `allmend people remove <handle>` work on local vaults. In a synced vault they exit 2
  with the reason.
- Exit codes follow R-3.3.x: 2 for usage, and the existing codes for conflict.

**MCP:**
- A read-only tool `list_people { vault? }` returns `[{ handle, name, kind, sources, role, former,
  open_tasks }]`.
- It is offered to read-only servers too (R-3.3.42's list grows by one).
- Its description says: "Whom tasks in this vault can be assigned to: people and agents. Assign
  with the exact `handle` (`@assign(sam)`, `@assign(agent:claude)`)."
- There is no MCP write tool for the list *(convention)*. Adding people is a person's act, through
  the app or the CLI. An agent that assigns an unknown handle still can (the format is free).

**Agent guide** (`AGENTS.md`'s managed block, crates/vault-core/src/vault/guide.rs; `allmend help
agents`): one line after "Assign a task with `@assign(name)`…":

> "To see whom you can hand work to, call `list_people` (or `allmend people`) and use a handle
> from it exactly; assigning to a name on no list still works but nobody may be watching it."

### 3.9 Lint

- There is no warning for an assignee on no list *(recommended in §Q2)*. Agents and people may
  assign freely, and the app marks such handles.
- Lint does report a `.allmend/members.json` it can't read, invalid entries in it, and a leftover
  file in a vault with a remote ("collaborators file in a synced vault: remove it or invite them in
  Settings").

### 3.10 Localisation

New catalogue keys in all 12 locales, written natively (CLAUDE.md):
- the combobox's options ("Add “{name}” as a collaborator", "Assign @{handle} anyway",
  "{name} (agent)", "(former member)", "(not a member)");
- Settings → People's texts;
- the Connect hint;
- the refusals.

Handles, `@assign`, `agent:` and product names are never translated. The word "collaborator"
is written as each market says it, not calqued: the translator picks the ordinary word for "someone
you work with" in the catalogue's register (for example "Mitwirkende" in de-DE and de-CH, without ß
in de-CH as always, "medarbetare" in sv). The localisation review checks it.
The CLI's English output is English only, as today.

### 3.11 Performance

- `people()` reads one small JSON file and `config.toml` (both already in memory after open:
  `members.json` is read with the config and refreshed on the same `refresh`), plus
  `list_assignees` (one pass over the index's tasks) and the agent sources `list_agents` already
  reads.
- History's agent list is read once per call, as today.
- The app loads the list once per vault and revision, shared through the same pattern as
  `SharedAgents.tsx`, not once per picker.

## 4. Options considered

**Where people live** (owner's direction in three steps, 2026-12-01):
- *One `members.json` shape, in the vault when local and in the device cache when synced*: chosen
  (§3.1). It is the owner's "So probably a members.json whether local only or synced?". There is
  one reader, the file travels with local vaults, and membership is never in vault files.
- *`[people.<handle>]` tables in `config.toml`*: the first draft, from the owner's "I suspect .toml".
  Replaced by the owner's later choice. It had the same travel properties for local vaults, but it
  mixes people into settings and gives a synced vault two shapes.
- *One vault file for both local and synced*: turned down. On a server it would put membership
  into vault files (CLAUDE.md hard rule) and into exports, and it would look like access control
  while not being any.
- *One per-device location for both*: turned down. In a local-only vault shared by git or Syncthing,
  collaborators wouldn't reach other devices or the vault's agents.
- *A note (`People.md`, one link per person)*: turned down. It is free-form and harder to validate.
  A rename of the note or a stray edit breaks the list. Every reader would need a second parser of
  a convention, where vault-core owns the format.

**Assign control:**
- *A combobox with autocomplete over one list*: chosen.
- *A strict select of known people only*: turned down. The owner asked for free-form assignment
  that autocompletes, and agents write any handle.

**Agent registration on Connect:**
- *Write `[agents.<name>]` at once*: chosen.
- *Rely on presence after first run*: today's behaviour. The agent is invisible until it runs, and
  only on this device.

**Renaming a handle:** see §Q6. Rewriting every `@assign(old)` token was considered and is not
recommended. It touches many files for a cosmetic change, it races with agents, and display names
already cover the need.

## 5. Tests and verification

- **vault-core, `members.json`:**
  - Round-trip: parse then write changes nothing for the canonical form.
  - Unknown fields are kept.
  - `add_person`, `set_person` and `remove_person` change only their entry's line (a diff test),
    record the actor in history, and refuse with `invalid` and `field`.
  - A damaged file is never saved over.
  - In a vault with a remote, every write is refused.
  - `retire_members_file` removes the file only after the choice, and the removal is undoable from
    history.
  - **Property tests (proptest):**
    - any list of valid entries round-trips;
    - the default handle is always valid and unique against existing handles;
    - vault-core's handle rule accepts exactly what the server's `Handle::parse` accepts, on a shared
      case table plus generated strings (one test each side, the same fixture file).
- **vault-core, `people()`:**
  - Each source alone and together.
  - A collaborator that is a member merges into one entry.
  - Case folding (`@assign(Sam)` ↔ `sam`).
  - Former members in a synced vault.
  - Agent names agree with `list_agents` (a property: every agent `list_agents` returns is in
    `people()` as `agent:<name>`, and vice versa).
- **vault-core, `register_agent`:**
  - It creates a table that isn't removed.
  - An existing table is left byte for byte.
  - Comments and order are kept.
  - A case twin writes to the existing table (R-3.3.88's rule).
- **Capture regression (step 1):**
  - `@agent:claude` assigns `agent:claude` (fails before the fix).
  - `@agent:` alone, `@agent:x)` and `@due` stay refused.
  - The capture fuzz and property tests are extended to handles with `:`.
  - The MCP `capture` tool gets the same check.
- **Sync (with app sync's step):**
  - The member cache is replaced in full: a member removed on the server is absent after the next
    round.
  - A failed members request keeps the last list.
  - No email appears in the cache.
  - The cache is never pushed (`is_synced` false).
  - Tested against the real server in a container (E5), as the existing sync tests are.
- **CLI:** `allmend people`, `add`, `rename` and `remove`, with JSON output and the exit codes.
- **MCP:** `list_people` in both modes, and the read-only list's test grows by one.
- **Guide:** the test that the guide's commands exist covers `people`.
- **App (vitest + Testing Library):**
  - The combobox's keys and ARIA attributes.
  - Add-as-collaborator then assign.
  - Unknown handle assign.
  - Former member label.
  - The capture picker inserting `@agent:claude` and the task getting the assignee.
  - The filter's labels.
  - Connect calling `register_agent` and the agent appearing in the picker.
  - Settings → People in both vault kinds.
- **i18n:** the completeness check covers the new keys in 12 locales.
- **e2e (Playwright, desktop and web):**
  - Connect an agent, then assign a task to it from the detail panel by typing "cla".
  - Add a collaborator from the picker.
  - Capture `@agent:claude`.

## 6. Build steps

Queue place: next, before insights. Each step gates on its own.

| # | Step | Estimate |
|---|---|---|
| 0 | Decisions (the §Q answers or assumptions; `.allmend/members.json` as a vault file, a format change), spec edits (01 "Layout" and a "Members" section; R-3.2.33, R-3.3.4 note, R-3.3.88 `register_agent`, R-3.6.17, R-3.6.18, R-3.6.68, R-3.6.78, R-3.7.9; new R-3.3.x `members.json`, R-3.10.x `people`, R-3.3.x `list_people`; 03 CLI/MCP; 06 "Settings"), the work file | 0.5 h |
| 1 | Capture fix: `@agent:<name>` assigns (core grammar, MCP `capture`, app picker); regression tests and properties | 0.5 h |
| 2 | Core: `members.json` read/write (canonical, CAS, history, damaged-file handling, remote refusal), `PersonHandle` with the shared case table, `people()`, `add_person`/`set_person`/`remove_person`, `register_agent`; bindings (Tauri, WASM, `api.ts` types); tests and properties | 2 h |
| 3 | CLI `allmend people` and subcommands; MCP `list_people`; the agent guide line; tests | 1 h |
| 4 | Connect writes `register_agent` with the row's product name; hint text; tests | 0.5 h |
| 5 | App: `AssigneePicker` (combobox, add-as-collaborator, unknown and former handles), used in the detail panel and the capture picker; filter labels; Settings → People (local list, synced members and leftovers); tests | 2.5 h |
| 6 | The 12 catalogues written natively; e2e journeys desktop and web; screenshots; the review loop on the touched units; README claims | 0.5 h |
|   | **Total** | **7.5 h** |
| (app sync) | Member cache from `GET /vaults/{id}/members` at sign-in and each round (atomic replace, keep on failure), `retire_members_file` on first connection (CLI `remote set`/`clone` and the app); real-server tests. Added to app sync's plan, not to this total | +1 h |

## Q. Questions for the user

Each recommended answer is built as an assumption unless the owner answers first, written into the
spec marked as assumed on 2026-12-01 (confirmed 2026-12-08) and listed in the work file. §Q1–§Q5 restate the
owner's own direction of 2026-12-01 and only need a confirmation.

**Where people live**

1. **Where collaborators and members are kept.** (a) *(recommended; the owner's direction)* One
   `members.json` shape: `.allmend/members.json` in a local-only vault, as a vault file that travels
   with it and is written only by vault-core. In a vault on a server, a device cache
   `.allmend/local/sync/members.json`, replaced from the server, never a vault file. This adds
   `.allmend/members.json` to the vault format (01 "Layout"), a format change that needs your
   confirmation. (b) Everything in `config.toml` (`[people.<handle>]`): this puts membership into
   vault files on a server, against the hard rule. (c) Everything in a per-device cache: a local
   vault's collaborators wouldn't reach your other devices or its agents. (d) A note (`People.md`):
   free-form, harder to validate, easy to break by editing.
2. **A lint warning for an assignee on no list.** (a) *(recommended)* No warning. Assigning stays
   free; the app shows such a handle as written (and as "former member" in a synced vault). (b) An
   info-level lint note "assigned to a handle on no list", off by default and turned on by a
   `config.toml` key. (c) Always a warning (agents that assign freely would make lint noisy).
3. **Whether a typed assignee is checked against the list.** (a) *(recommended)* No. Any valid
   handle assigns. In a local vault an unknown name offers "Add as a collaborator" and still
   assigns. In a synced vault it offers "Assign @lee anyway (not a member)". (b) In a synced vault,
   only members and agents can be assigned from the app (agents and the CLI still write anything).
   (c) Only names on the list, everywhere.

**Members after sync** (owner: "synced on connection every time, so old users get cleaned up")

4. **What happens to members and old collaborators when a vault is on a server.** (a)
   *(recommended; the owner's direction)* The member cache is replaced in full at every connection
   and sync. Offline shows the list as of the last connection. A synced vault offers its members and
   agents, not local collaborators. When a local vault is first connected, its collaborators are
   offered once as invites (until sharing exists: "Keep for later" or "Remove"), then the file is
   retired by the core after your choice. Leftover collaborators that match no member are listed in
   Settings with Remove and Invite, never deleted silently. (b) Keep local collaborators beside the
   members in a synced vault, marked "not a member". (c) Delete the collaborators file on
   connection without asking.
5. **Tasks still assigned to someone no longer a member.** (a) *(recommended; the owner's
   direction)* Their `@assign(handle)` stays. They show as "@sam (former member)", and the
   "Assigned to" filter lists them so their tasks can be reassigned. A handle that never was a
   member (one an agent typed) shows the same way, since nothing records past members. (b) The
   same, worded "(not a member)", which is also true for a handle that never was one. (c) Offer
   "Reassign all to…" in Settings when a member disappears (a bulk rewrite you start; adds ~1 h).

**Renames, agents, and you**

6. **Renaming or removing a collaborator, and existing tasks.** (a) *(recommended)* The display
   name is editable and the handle isn't. Tasks are untouched because they hold the handle. Removing
   a collaborator keeps their tasks' `@assign`, shown as written. To change a handle, add the new
   person and reassign. (b) Changing a handle rewrites every `@assign(old)` in the vault as one
   recorded change (many files, can race with agents). (c) A handle change keeps the old one as an
   alias that still matches.
7. **What Connect writes for the agent.** (a) *(recommended)* `[agents.<name>]` with `label` set to
   the agent app's name ("Claude Code", "Codex CLI"; for "Another agent", no label), so the list
   shows "Claude Code (agent)". It is editable later on the Agents page. (b) The table with only
   `claim = "assigned"` (the default, written out), so the list shows "claude (agent)". (c) Write
   nothing; the agent appears after its first run (today).
8. **Whether "Me" gets a local identity now.** The local app has no handle today, so it offers no
   "Me" filter and "Take this" assigns nobody (R-3.6.68, R-3.6.70). (a) *(recommended)* Not now.
   Signed in to a server, "Me" is your member handle (app-sync §Q7); local vaults stay as today.
   (b) A per-device "This is me" choice in Settings → People that picks one collaborator, kept in
   app storage (never a vault file), so "Me" and "Take this" work locally (~1 h more). (c) A `me`
   mark in `.allmend/members.json` (wrong for a vault shared by git, where each device is a
   different person).
9. **How members are named.** The server stores no display name for an account, only the email
   and the handle. (a) *(recommended)* Show members by handle (`@sam`) for now. A display name on
   accounts comes with phase 4 sharing and then fills the cache's `name`. (b) Add an optional
   display name to accounts in this round (server migration, API and account settings; ~2 h more).
   (c) Show the email's local part (puts email-derived text where agents read).
10. **Whether agents can add people through MCP.** (a) *(recommended)* No. `list_people` is
    read-only. People add collaborators in the app or the CLI, and agents may still assign any
    handle. (b) An `add_person` MCP tool for editor agents.

## Q-a. Answers

- **§Q1 (a)**, the owner's own direction: "So probably a members.json whether local only or
  synced?" (product owner, 2026-12-01), after "what makes sense for both local only, as well as
  synced from sync server, but available offline? I suspect .toml?" and "I think the list of
  collaborators, if using sync server, should be synced on connection every time, so old users get
  cleaned up." `.allmend/members.json` is a vault file of local-only vaults: a format addition in
  docs/spec/01 ("Layout", "Members"), R-3.1.82.
- **§Q1 to §Q10, each its recommended answer:** "take your recommendations." (product owner,
  2026-12-01). §Q4 and §Q5 restate the owner's "synced on connection every time, so old users get
  cleaned up".

Recorded in decision 2026-12-01-who-a-task-can-be-assigned-to-one-people-list-from-members-j; the
technical choices in 2026-12-01-person-handles-share-one-case-table-with-the-server-a-remote.

## Built

Steps 0 to 6 (the "(app sync)" row stays app sync's: the member cache is read when it exists, but
nothing writes it yet, and `retire_members_file` is not built). Spec: R-3.1.82 to R-3.1.84,
R-3.3.105, R-3.3.106, R-3.6.122 to R-3.6.124, R-3.10.45, R-3.10.46, and R-3.2.33, R-3.3.4, R-3.3.42,
R-3.3.88, R-3.6.17, R-3.6.18, R-3.6.68, R-3.6.78 and R-3.7.9 amended.

- **Step 1, the capture fix:** a capture handle is a letter or digit then letters, digits, `_`,
  `.`, `-`, or `agent:` followed by such a name; `@agent:` alone, `@agent:x)` and `@sam:x` stay
  text (R-3.7.9). A regression test in the grammar, the MCP `capture` tool and `allmend add`, and
  property tests: any valid handle assigns, and the title never keeps an assign token.
- **The file:** `crates/vault-core/src/vault/members.rs`; the canonical form written by hand, one
  entry per line, entries without a valid handle kept and sorted last; a file not UTF-8, not JSON,
  of another shape, without `version` 1 or of a newer version is damaged.
- **A remote** is `.allmend/local/remote.json` (R-3.3.62).
- **Damaged file:** "Start a new list" moves it aside as `.allmend/members.json.damaged-<YYYYMMDDTHHMMSSZ>`
  (UTC), recorded in history (confirmed 2026-12-08).
- **Synced vault:** add and rename are refused (refusal `syncedVault`); remove is allowed for
  leftovers, and the last one removes the file (confirmed 2026-12-08). "Members as
  of" reads the cache's `as_of`.
- **Handles:** the rule is vault-core's `PersonHandle::parse`, which the server's `Handle::parse`
  calls (one implementation, E2); both are tested on the case table
  `crates/vault-core/src/vault/person_handles.txt`, with a proptest that they agree; the default
  handle also drops a leading `-` or `_` and a trailing `-`, and is `person` when nothing is left.
- **`people()`:** agents come from one helper shared with `list_agents` (`known_agents`); an agent
  assigned only on a closed task is listed as in use (it isn't on the Agents page); the cache and
  file are read on every call. `default_person_handle(name)` gives the picker and Settings the
  handle an add would write.
- **Lint:** `invalid-members-file`, `invalid-member-entry`, `members-file-on-server`, warnings
  (R-3.1.84).
- **CLI and MCP:** `allmend people [add|rename|remove]` with the text output of R-3.3.105 (its
  wording confirmed 2026-12-08); `list_people` read-only; the agent guide is version
  20.
- **App:** the `AssigneePicker` combobox in the detail panel also opens on a click, listing
  everyone before anything is typed (confirmed 2026-12-08); the capture `@` picker
  lists the people list with names; the filter's options are named from it; Settings → People is
  one block per mounted vault, after Agents.
- **Connect** registers the agent as soon as the setup is given: Connect done, or the sandbox or
  Copy setup shown (confirmed 2026-12-08).
- **Not built this round:** "Give this to an agent" (R-3.6.85) still lists agents as before, not
  through the picker.
- **e2e:** the journeys in `app/src/test/e2e/people.e2e.ts` (connect then assign by typing,
  add a collaborator from the picker, capture `@agent:claude`), on web and desktop.

**The "(app sync)" row (2026-12-23, docs/proposals/app-sync.md "Built").** The member cache is
written: a sync round replaces `.allmend/local/sync/members.json` from `GET /vaults/{id}/members`
once it is a minute old, for the desktop, the web and the CLI alike (task app-sync/18; decision
2026-12-22-a-sync-round-replaces-the-device-s-member-cache-from-the-ser; real-server tests in
crates/vault-wasm/src/sync.rs). Signed in, "Me" and "Take this" use the member handle (app-sync §Q7,
R-3.6.68); Settings shows a synced vault's members read-only (R-3.6.170). Still not built:
`retire_members_file` on first connection, and agent tokens as list entries (phase 4).
