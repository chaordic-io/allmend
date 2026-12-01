---
title: 'Person handles share one case table with the server; a remote means .allmend/local/remote.json'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format, agents]       # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.10"]        # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/vault/members_tests.rs, crates/allmend-server/src/handle.rs, crates/vault-core/src/session/tests/people_list.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building docs/proposals/people-and-agents-list.md steps 2 and 3 (decision
2026-12-01-who-a-task-can-be-assigned-to-one-people-list-from-members-j): vault-core needs the
server's member handle rule (R-3.8.9) for collaborators, needs to know whether a vault is on a
sync server, and writes a JSON file that must merge line by line.

## Decision

- **The person handle rule lives in vault-core** (`PersonHandle::parse`,
  `crates/vault-core/src/vault/members.rs`), and the server's `Handle::parse` calls it: one
  implementation for a member's and a collaborator's handle (E2). The server keeps its own `Handle`
  type with `from_email` and the suffixes. One case table,
  `crates/vault-core/src/vault/person_handles.txt`, is read by a test in each crate (vault-core and
  `allmend-server`'s `handle.rs`), and a proptest in the server crate checks that `Handle::parse`
  and `PersonHandle::parse` accept exactly the same strings. R-3.1.83.
- **A vault is on a sync server when `.allmend/local/remote.json` exists** (R-3.3.62, the CLI's
  remote; app sync writes the same file). R-3.1.82.
- **`members.json` is read on each `people()` / `people_file()` call**: one small file, so the
  list never lags the file and needs no refresh hook.
- **One helper (`known_agents`) gives the agents** to both `list_agents` and `people()`, so the
  people list and the Agents page can't disagree (a proptest checks it). R-3.10.45.
- **The canonical form is written by hand**, not by `serde_json`'s pretty printer, which would put
  each entry's fields on lines of their own: one entry per line is what lets git and Syncthing merge
  two devices' edits line by line. R-3.1.82.
- **`remove_person` is allowed in a synced vault** (only for leftovers; add and rename are
  refused), and the file goes with its last entry. R-3.10.46.

## Alternatives turned down

- Reusing the server's `Handle`: vault-core can't depend on `allmend-server` (the server depends on
  vault-core).
- Two copies of the rule guarded only by the shared table: tried first, and the duplication gate
  (`make dup`) flagged the two identical parse bodies, so the server now calls vault-core's.
- The sync state (`.allmend/local/sync/state.json`) as the marker of a remote: it is written only
  after a first round, so a vault just attached would still take collaborators.
- Caching the file with `config.toml` and refreshing it with it: more state for a file of a few
  hundred bytes.
