---
title: Procedures — SOPs with decision points and branches, run as task trees
status: built                # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [format, ux]
decisions: [2026-11-27-procedures-have-branches-from-the-start-vault-wide-and-per-project, 2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia, 2026-11-28-morning-answers-notes-tree-projects-agents-md-print-licences, 2026-12-01-a-run-records-its-procedure-s-version-as-a-hash-of-its-steps]
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. The spec and `docs/decisions/` are updated in the build steps,
> not here.

## Request (verbatim)

"No, I was more curious about your thoughts on how to do more complex SOP-style workflows with
decision points. Document them in a note, and point a task at it, or something more sophisticated?"
(product owner, 2026-11-27)

"I think we want to support branches straight away. For procedures, I think we need to have global
ones, and project based ones, in their own folder." (product owner, 2026-11-27)

"Or maybe procedures can be defined anywhere, but we mark them, via UI, stored as front-matter in
source?" (product owner, 2026-11-27)

## Summary

- **A procedure is a note** in a `procedures/` folder (the vault's or a project's), or marked
  `type: procedure` in its front matter elsewhere, by "Mark as procedure" in its "…" menu (§Q0 (c),
  recommended, as projects work). A procedure inside a project's
  folder is that project's; any other is vault-wide. Plain markdown: steps as a checklist, decision points as a step
  whose options are subtasks, each option naming the section of the note it continues with.
- **A run is a task tree.** "Start procedure" makes a task for the run with the procedure's steps
  as subtasks, its inputs filled in (`{{client}}`), and the procedure linked.
- **Decision points are the decision handoff** of docs/proposals/agent-collaboration.md: a task
  assigned to whoever decides, the options as subtasks; the steps after it are `@blocked-by` it.
- **Branches from the start:** completing a decision with an option ticked adds that option's
  section's steps to the run, in the same write; branches not taken never appear. Branches may
  nest, and join back to the steps after the decision.
- **No workflow engine and no second format:** the core expands; people and agents read prose.
- **CLI and MCP:** `allmend procedures`, `allmend run <procedure> --set client=Acme`, MCP
  `list_procedures` / `start_procedure`; deciding is completing the decision task (`complete_task`
  with the option), so agents and people use the same operations.
- **Effort:** about 1.5 build days in 6 steps (§6), after people + agents (it needs nested
  subtasks, `@blocked-by` and the Outcome).

## Assumptions

None yet beyond §Q: every point not settled by the request is a question there.

## Purpose fit

Section 0: "a shared workspace where people and their agents work as equals, in plain files you
own". A procedure is a file anyone can read and edit; a run is ordinary tasks, so its progress shows
in every list, view and the Changes feed; a decision point is where an agent stops and a person
decides (or the other way round), with the answer written down where the agent reads it. Moves the
success measure "an agent session leaves the vault lint-clean" (runs are checked by lint). No
non-goal is touched (no permissions finer than a vault: a project's procedures are visible to the
vault like everything else).

## 1. Current state

- Notes with front matter `type:` (docs/spec/01-vault-format.md:60); projects as folders
  (01-vault-format.md:192); new tasks of a project go into its `index.md`.
- Heading links `[[Note#Heading]]` (01-vault-format.md:246).
- Tasks with subtasks in the format; nested subtasks in lists, `@blocked-by`, the Outcome and
  `get_task` with blockers are accepted but not built (agent-collaboration.md, steps 1, 2, 4).
- No templates of any kind today.

## 2. Requirements and sources

None external. The format rules of 01-vault-format.md apply (forgiving on read, canonical on write,
minimal writes, `@id`s kept).

## 3. Design

### The procedure note

```markdown
---
type: procedure
inputs: [client, plan owner]
---
# Client onboarding

- [ ] Create the shared folder for {{client}}
- [ ] Send the welcome pack @assign({{plan owner}}) @due(+2d)
- [ ] Decide: which plan is {{client}} on? @assign({{plan owner}})
  - [ ] Standard → [[#Standard setup]]
  - [ ] Enterprise → [[#Enterprise setup]]
- [ ] Kick-off call with {{client}}

## Standard setup
- [ ] Turn on the standard workspace

## Enterprise setup
- [ ] Ask security for the review
- [ ] Decide: did the review pass?
  - [ ] Yes → [[#Enterprise go-live]]
  - [ ] No → [[#Enterprise setup]]

## Enterprise go-live
- [ ] Turn on SSO
```

- **Where (§Q0, recommended (c)):** any note in a `procedures/` folder, and any note elsewhere whose
  front matter says `type: procedure`, as projects are the folders in `projects/` plus folders
  marked elsewhere (01-vault-format.md:189-196). "Mark as procedure"
  / "Unmark" in a note's "…" menu writes or removes that one line (a minimal write); the CLI and MCP
  do the same (`allmend mark <note> procedure`, *(name a convention)*). **Scope from where it
  lives:** inside a project's folder, at any depth, it is that project's; anywhere else it is
  vault-wide. "New procedure" makes the note in `procedures/` (the vault's, or the project's)
  *(convention)*, so they gather in one place by default without the folder being required. The
  index lists procedures from the front matter it already reads, so finding them costs nothing.
- **Steps:** the task list before the first `##` heading is the main path. Each `##` section is a
  branch, reached only from an option.
- **Decision point:** a step with at least one subtask whose text ends in `→ [[#Section]]`. Its
  options are those subtasks; an option without an arrow just records the choice and continues.
- **Join:** after a branch's steps, the run continues with the main path's step after the decision
  (the kick-off call above, whichever plan). A branch can instead end by pointing on (the review
  loop above goes back to "Enterprise setup").
- **Inputs:** `{{name}}` anywhere in a step; `inputs:` lists them in the order "Start procedure" asks
  for them. Dates relative to the start (`@due(+2d)`) become dates when the run starts.

### A run

- "Start procedure" (app), `allmend run`, MCP `start_procedure` ask for the inputs and write one
  task: `- [ ] Client onboarding: Acme [[procedures/Client onboarding]] @procedure(procedures/Client onboarding.md)`
  with the main path's steps as subtasks, up to and including the first decision; the steps after
  a decision are written `@blocked-by` the decision. Where the run task goes: §Q2.
- `@procedure(path)` is a new token *(the name is a convention)*: it marks the run, links it back
  (backlinks show a procedure's runs) and is what the core expands from. A project procedure's run
  belongs to that project.
- The decision step becomes a decision task (agent-collaboration §5): assigned, the question as its
  title, the options as its subtasks.

### Expanding a branch

- **When:** a decision task is completed with one option ticked (the app's Outcome dialog, the
  CLI/MCP `complete_task` with the option). In the same write, the core inserts the option's
  section's steps after the decision (with its inputs filled from the run), and the following
  steps' `@blocked-by` move to the branch's last step. Nested decisions inside it work the same.
- **Read from where:** §Q1.
- **Ticked in a plain editor** (no core op): the app's watcher notices a completed decision whose
  branch is not expanded, and `allmend lint` reports it (`procedure-branch-pending`); `lint --fix`
  and the app's notice ("Continue the run") expand it.
- **Loops:** a branch that points back adds its steps again (each pass is new tasks, so the run's
  history reads in order). §Q3.

### Lists and the UI

- Sidebar: "Procedures" under Notes (the vault's), and on a project's page a Procedures tab;
  "Start procedure" in the command palette and in each procedure's "…" menu.
- A run shows as a task with subtasks (nested subtasks, agent-collaboration step 1), with progress
  (3/7) and its procedure linked. `procedure:` in queries finds runs of a procedure *(convention)*.
- The agent guide (AGENTS.md) gains a "Following a procedure" part in the step that builds it.

## 4. Options considered

- **A workflow engine (BPMN, YAML state machines):** turned down: a second format beside markdown,
  state outside the files, many moving parts (E1), and agents follow prose well.
- **A note and a task pointing at it, nothing else:** turned down by the product owner's request
  for branches straight away; also leaves runs invisible and decision points unenforced.
- **Expand every branch at start, untaken ones cancelled:** turned down: clutters the run, and
  loops can't be written out in advance.
- **Only notes in a `procedures/` folder (the vault's and each project's) are procedures:** the
  product owner's first suggestion; the alternative to §Q0 (a), kept as §Q0 (b). Simpler to explain,
  but a procedure kept with the notes it belongs to (a runbook next to the system it is for) would
  have to move, and a note becoming a procedure is a move instead of a one-line change.
- **One `procedures/` folder with a project field:** turned down: the product owner asked for a
  project's procedures in their own folder, so they move with the project.

## 5. Tests and verification

- Property tests: parse then write a procedure note changes nothing; a run's expansion never drops
  text from the run's file; every option of every decision expands to exactly its section's steps.
- Golden cases: the example above, nested decisions, a loop, an option without an arrow, a missing
  section (lint error, nothing expanded), inputs left empty.
- CLI and MCP tests for `run`, `procedures`, `complete_task` with an option; a browser journey:
  start a run, decide, see the branch.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Format: procedure notes (folders, sections, decisions, options with targets, inputs); lint rules | ~2 h |
| 2 | `start_procedure` in the core; `@procedure`; inputs and relative dates; CLI `run`, `procedures`; MCP | ~2 h |
| 3 | Branch expansion on deciding; nested decisions; loops; `lint --fix` for a pending branch | ~2.5 h |
| 4 | UI: Procedures in the sidebar and on a project's page; "Start procedure" with its inputs; run progress | ~2.5 h |
| 5 | The decision dialog picks the option (the Outcome, agent-collaboration step 4) and continues the run | ~1 h |
| 6 | Agent guide: following a procedure; spec and decisions | ~0.5 h |

## Q. Questions for the user

0. **How does a note become a procedure?** Options: (c) like projects: any note in a
   `procedures/` folder (the vault's, or a project's), plus `type: procedure` in its front matter as
   the escape hatch elsewhere, set by "Mark as procedure" *(recommended: the same shape as projects,
   a default place plus a marked exception, 01-vault-format.md:189-196; a runbook can still stay
   beside what it is for)*; (a) only marked notes, anywhere (looser than projects, which mark folders,
   not notes); (b) only notes in a `procedures/` folder. Scope in every option: inside a project's
   folder it is that project's, else vault-wide.
1. **A run's branches come from which version of the procedure?** Options: (a) the procedure as it
   is when the branch is chosen, with a notice on the run when the procedure changed since it
   started *(recommended: simple, and a fixed SOP reaches runs in flight)*; (b) the version the run
   started with, from version history (needs version history built and kept for as long as runs
   last); (c) copy every branch into the run at start, hidden until chosen.
2. **Where does a run's task go?** Options: (a) a project procedure's run into the project's
   `index.md` (as its new tasks do), a vault-wide one into the Inbox, both changeable when starting
   *(recommended)*; (b) always a new note per run (`runs/Client onboarding — Acme.md`); (c) always
   the Inbox.
3. **Loops: allowed?** Options: (a) yes, each pass adds new steps, lint warns after 10 passes
   *(recommended)*; (b) no, an option may only point to a section further down.
4. **Can a project's run use a vault-wide procedure, and is a project's procedure offered outside
   the project?** Options: (a) a project offers its own procedures first, then the vault's; the
   vault's palette offers vault-wide ones only *(recommended)*; (b) every procedure everywhere.
5. **Where in the queue?** Options: (a) right after people + agents, before LikeC4 *(recommended: it
   builds on them)*; (b) after version history; (c) later.

## Q-a. Answers

- §Q0: (a), marked anywhere by front matter with "Mark as procedure", as projects now are
  (product owner, 2026-11-28: "Same model"; docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
- Branches from the start; procedures vault-wide and per project (product owner, 2026-11-27, quoted
  in the request); docs/decisions/2026-11-27-procedures-have-branches-from-the-start-vault-wide-and-per-project.md.

- §Q1–Q5: every recommendation (product owner, 2026-11-28: "Take recommendations on all.");
  docs/decisions/2026-11-28-morning-answers-notes-tree-projects-agents-md-print-licences.md.

## Built

Current state checked against the code on 2026-12-01, before step 1; §1 had moved on:
- §Q0 is answered (a): a procedure is a note marked `type: procedure`, anywhere; there is no
  `procedures/` folder rule (Summary and §3 "Where" still describe (c)). Projects are folders
  whose `index.md` says `type: project`, with no `projects/` folder
  (decision 2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia).
- Nested subtasks in lists, `@blocked-by` (R-3.1.70), the Outcome (R-3.1.71) and `get_task` with
  blockers and their answers (R-3.10.31, R-3.3.80) are built, not "accepted but not built". A
  decision's options are its direct subtasks; "ticked" is done.
- Templates exist (R-3.1.75, R-3.1.76): their tasks are no tasks, `{{…}}` they do not know are
  kept for a procedure's inputs. Procedures reuse that flag and that expansion
  (decision 2026-12-01-a-procedure-s-steps-are-hidden-by-the-template-flag-in-the-i).
- Version history is built: every write of a run is one change with its actor, undoable; §Q1's
  answer (a), the procedure as it is now, stands.
- `complete_task` had no option: it gains `option` (R-3.3.103), and `complete` too (R-3.10.43).

- **Step 1 (2026-12-01): format and lint.** `vault_core::format::procedure` reads a procedure
  (main path, `##` sections, decisions, options with sections, inputs, relative dates) and gives
  a run's steps; R-3.1.77, R-3.1.80; lint codes `procedure-missing-section`,
  `procedure-unknown-input`, `procedure-invalid-inputs`, `unknown-procedure`,
  `procedure-branch-pending`, `procedure-loop`. The index hides a procedure's tasks with the
  template flag. Adjusted: `->` is an arrow too; a `#` heading after a section returns to the main
  path (assumed).
- **Step 2 (2026-12-01): starting a run.** `ops::start_procedure`, the session's
  `start_procedure`, `mark_procedure`, `unmark_procedure` and `procedures()` (R-3.1.78,
  R-3.10.43); CLI `allmend procedures`, `allmend run`, `allmend procedure mark|unmark`
  (R-3.3.102); MCP `list_procedures`, `start_procedure` (R-3.3.103); the Tauri command
  `core_procedures`, the WASM `procedures`, the TS types, `api.procedures` and the fakes.
  Adjusted, all assumed 2026-12-01: the run keeps its inputs as `Inputs:` bullets (a branch is
  filled from them later; the proposal did not say where they live); every task of a run gets an
  `@id`; every top-level step after a decision waits on the nearest decision before it; options in
  the run link to the procedure's section (`[[Procedure#Section]]`), since `[[#Section]]` would be
  broken there; the run's title is the procedure's title and the first input; marking is
  `allmend procedure mark`, as `project mark`.
- **Step 3 (2026-12-01): branches.** `ops::continue_run`, `continue_pending` and `decide`;
  `complete` continues a run in the same change, through `ops::then`
  (decision 2026-12-01-a-decision-s-completion-and-its-branch-are-composed-by-a-lin); nesting
  and loops; `lint --fix` adds a pending branch; `complete_task`/`allmend done` take `--option`
  (R-3.1.79). Adjusted, assumed 2026-12-01: the chosen option gets `@continued` once its branch is
  in (the marker lint and `--fix` read); a branch's relative dates count from the day it is added;
  several ticked options add nothing until all but one are unticked. Left for step 4/5: the
  notice when the procedure changed since the run started (§Q1 (a)), the app's watcher notice
  "Continue the run", `procedure:` in queries, and "New procedure" in `procedures/`.
- **Step 4 (2026-12-01): the app.** The Notes tab's "Procedures" (vault-wide ones) and a project's
  third tab "Procedures" (its own, then the vault's, from the core's `offered_procedures`, now
  `offeredProcedures` on both bridges), "Mark as procedure" / "Unmark as procedure" and "Start
  procedure…" in a note's "…" (editor and notes tree, the open editor saved first), "New procedure"
  in `procedures/` of the vault or the project, the one field's "Start procedure" and "New
  procedure", and the start dialog: one field per input, "Add to" (§Q2 (a)), a refused value marked
  on its field (`invalidInput` refusal) (R-3.6.117 to R-3.6.119, R-3.10.44). Run progress: the
  task detail's `run` (R-3.10.44) on every task of a run, shown as "Procedure run" with the
  procedure, "N of M steps done" and the decision it waits on (R-3.6.120). `procedure:` in queries
  (R-3.2.35). Adjusted, assumed 2026-12-01: no input is required; the section and the tab's place.
- **Step 5 (2026-12-01): deciding.** The Outcome dialog asks a decision which option was chosen
  (radio buttons, one required) and sends `complete` with `option`, so the branch arrives in the
  same change (R-3.6.121). A decision ticked in a plain editor: the run's panel says so with
  "Continue the run" (`continue_run`, R-3.10.44). §Q1 (a)'s notice: a run records
  `@procedure-version` and its panel says when the procedure changed since it started (R-3.1.81;
  decision 2026-12-01-a-run-records-its-procedure-s-version-as-a-hash-of-its-steps). Adjusted,
  assumed 2026-12-01: an option is required; the notice is on the run's panel, not vault-wide.
- **Step 6 (2026-12-01): agents and docs.** AGENTS.md's "Following a procedure" (guide version 19)
  and the full guide's tokens and query terms; MCP `get_task` and `allmend show` give the run
  (R-3.3.104); the README; e2e journeys in app/src/test/e2e/procedures.e2e.ts (mark, start with an
  input, decide with an option and see the branch in the file; on desktop a run started through the
  real CLI with its progress in the app).
- **Built (2026-12-01): deciding settles the other options** (review question app-ui-tasks#1 and
  the e2e screenshots, where "Standard → …" stayed an open to-do after "Enterprise" was chosen):
  `complete` with `option` (the dialog, `allmend done --option`, MCP `complete_task`) ticks the
  option and cancels every other option not cancelled already, in the same change as the
  completion and the branch; inside a run and outside one alike (R-3.1.79, R-3.6.121; assumed
  2026-12-01, not confirmed).
- **Built (2026-12-01): a run's steps are always written open** (review question
  vault-core-format#6): a run and a branch copy every step as `[ ]` without `@done` or
  `@cancelled`, whatever the procedure note says, so a step written ticked there never makes a
  decision pending or a loop run on (R-3.1.78, R-3.1.79; assumed 2026-12-01, not confirmed).
