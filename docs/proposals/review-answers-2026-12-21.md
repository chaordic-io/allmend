---
title: Answers to the 22 open review questions (owner, 2026-12-21)
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-21
area: [format, ux]
decisions: [2026-12-21-the-owner-answers-the-21-open-review-questions.md]
---

> The owner's answers to the review questions that were open on 2026-12-21 (`discipline review
> questions` at commit b7c921b), to be built. Each answer is the reviewers' recommended option,
> except where noted. The spec and `docs/decisions/` are updated in the build steps.

## Request (verbatim)

"Take all recommendations" for questions 1–18 and 20; Q19 "Claude Code + Copilot in CI"; Q21 "Check,
keep if unsure" (product owner, 2026-12-21, asked before building docs/proposals/app-sync.md:
"Build out the entire sync/web proposal, as intended, to the end running our discipline process.")

## Summary

- 21 review questions, answered; nothing was built on them before.
- Built in eight tasks, one per area (below), each with the regression test the question describes
  and the spec text it changes.
- Every question is closed with `discipline review answer` once this proposal is accepted, pointing
  here; the review loop then reviews what each task changed.

## Assumptions

None: every point is answered.

## Purpose fit

Bug fixes and rule clarifications the review loop found in built features; they keep edits from being
refused for false reasons, claims and Restore from misbehaving, and the shell from damaging other apps'
configs (docs/SPEC.md section 0: never lose an edit, agents and people on the same files).

## Questions and answers

### Links and renames

**Q1.** [vault-core-session] Renaming or moving a file onto the name a dangling link already uses is refused as if a link were broken (crates/vault-core/src/session/file_ops.rs:389)
   unclear: Example: `Work/logo.png` was deleted, and R-3.1.68 leaves `![[logo.png]]` in notes as written, pointing nowhere. The user then renames `Work/logo 2.png` to `logo.png` to repair those links. `ops::rename_file_links` skips links that resolve to nothing. Afterwards `![[logo.png]]` resolves to the new path, so `check_links_kept` sees a target change from None to Some(File(Work/logo.png)). It refuses the op with `invalid`, undoes the rewrite, and says the note "links to `Work/logo 2.png` in a way that can't be rewritten", which is false. R-3.10.25 lists the failures the check exists for: a reference-style link, a destination with a title, or a name the parse reads otherwise. A dangling link becoming resolvable is not on that list. A note rename onto a dangling link's target is never refused this way. The doc comment says "every other one as it did", which is stricter than the spec. Nothing decided covers it, and no test has a dangling link.
   - option: Refuse it with the current misleading message (current behaviour)
   - option: Allow it: a link that resolved to nothing before and resolves to the moved file afterwards counts as kept, as with note renames
   - option: Refuse it, but with a message that names the dangling link the new name would capture
   recommended: Allow it: a link that resolved to nothing and now resolves to `to` counts as kept. This matches how a note rename treats dangling links and lets users repair links by renaming. Add a test with a dangling link.

**Answer (owner, 2026-12-21):** Allow it: a link that resolved to nothing and now resolves to `to` counts as kept. This matches how a note rename treats dangling links and lets users repair links by renaming. Add a test with a dangling link.

**Q3.** [vault-core-session] A link to another file with the same name, taken over by the moved file, still gets the false "can't be rewritten" reason (crates/vault-core/src/session/file_ops.rs:190)
   unclear: The change gives the true reason (`danglingLink`) only when a link that pointed nowhere would now point at `to` (`w.is_none() && *n == at_to`). A wiki link by file name can also be taken over from a file that exists. `resolve_wiki` looks the name up with `t.first(Table::Name, ..., &|_| false)`, and that returns the first path of the name's BTreeSet. Example: `Plan.md` holds `[[logo.png]]`, which resolves to `Work/logo.png`. The user renames or moves `Z/x.png` to `A/logo.png`. `A/logo.png` sorts first, so the link now resolves to the moved file. The op is refused with "`Plan.md` links to `Z/x.png` in a way that can't be rewritten", but Plan.md never linked to `Z/x.png`. It carries no `refusal`, so the app falls back to the generic "input isn't valid" text. This is the same class of false reason that review question vault-core-session#2 was about. The new kind cannot simply be reused, because its copy says the link target "isn't in this vault", which is false here. R-3.10.25 and the 2026-11-28 decision cover only the dangling case, so the user has to decide what this case should say and whether it is refused at all.
   - option: Keep it as it is: refused with the "can't be rewritten" message and no refusal kind (current behaviour)
   - option: Refuse it with a new refusal kind (e.g. `linkTakenOver { note, link }`) and its own catalogue text: the link would switch from the file it points at to the moved file
   - option: Widen `danglingLink` to any link whose target would change to the moved file, and reword its copy so it no longer says the target isn't in the vault
   recommended: Refuse it with a new refusal kind and its own text, so the reason is true. The check already has the parts it needs: classify `w != n && *n == at_to` the way the dangling case is classified.

**Answer (owner, 2026-12-21):** Refuse it with a new refusal kind and its own text, so the reason is true. The check already has the parts it needs: classify `w != n && *n == at_to` the way the dangling case is classified.

### Blockers

**Q5.** [vault-core-session] add_blocker with a blocker whose @id is a duplicate links the task to a different task, or to itself (crates/vault-core/src/session/write.rs:154)
   unclear: Op::AddBlocker resolves both addresses with `locate` and then calls ops::add_blocker. That function refuses `task == blocker` by address, and an *invalid* blocker id, but it writes the blocker's existing id without checking that the id resolves back to that blocker. With a duplicate id (a copied line, which lint reports as `duplicate-id` until `lint --fix`), say `- [ ] A @id(t-xxxx)` on line 1 and `- [ ] B @id(t-xxxx)` on line 2, adding B as A's blocker writes `@blocked-by(t-xxxx)` on A. Under R-3.1.70 that value resolves to the first task in path order, which is A itself. So A ends up blocked by itself until it is closed, the result R-3.10.29 refuses as `invalid` when it is asked for directly. If the earlier duplicate is some third task, the user picks B and the chip shows the other task instead. The spec does not say what add_blocker does when the blocker's id does not resolve to the blocker.
   - option: Current: write the blocker's id as it is, even when it resolves to another task (possibly the blocked task itself)
   - option: Refuse with `invalid` when the blocker's @id does not resolve to that blocker (R-3.2.22 first-in-path-order), with a message that names the duplicate id
   - option: Give the blocker a fresh @id in that case (this rewrites an existing @id, against 'keeps @ids')
   recommended: Refuse with `invalid` when the blocker's existing @id resolves to a different task. This matches the existing refusal of an invalid id, keeps every @id unchanged, and never creates a self-block.

**Answer (owner, 2026-12-21):** Refuse with `invalid` when the blocker's existing @id resolves to a different task. This matches the existing refusal of an invalid id, keeps every @id unchanged, and never creates a self-block.

**Q6.** [vault-core-format] `unknown-blocker` and `blocker-cycle` also warn on done and cancelled tasks, so finished work keeps the vault from being lint-clean (crates/vault-core/src/lint/blockers.rs:33)
   unclear: `lint_blockers` runs over every task that has `@blocked-by`, whatever its checkbox says. Take `- [x] Ship @blocked-by(t-gone)`, whose blocker was deleted after Ship was done, or two tasks that blocked each other and are both done now. Each keeps raising a Warning forever. A vault counts as lint-clean only when it has no errors or warnings, so the only way to clear these is to edit closed tasks. R-3.1.70 says "In a cycle each open task with an open blocker is blocked, lint warns `blocker-cycle` on each" and "A missing blocker blocks nothing, lint warns `unknown-blocker`". It does not say whether a closed task, or a cycle whose tasks are all closed, should warn. The proposal (agent-collaboration.md lines 157 and 178-180) does not settle it either, and the lint test r_3_1_70_blockers_are_linted has no closed task with a missing blocker and no closed cycle.
   - option: Warn on every task, open or closed (current behaviour)
   - option: Warn only on open tasks: `unknown-blocker` on an open task's missing blocker, and `blocker-cycle` only on open tasks of a cycle
   - option: Warn as Warning on open tasks and as Info on closed ones
   recommended: Warn only on open tasks. A closed task's blockers no longer affect anything (R-3.2.34), so a warning there cannot be acted on usefully. Record the answer in R-3.1.70.

**Answer (owner, 2026-12-21):** Warn only on open tasks. A closed task's blockers no longer affect anything (R-3.2.34), so a warning there cannot be acted on usefully. Record the answer in R-3.1.70.

**Q7.** [vault-mcp] May update_task's generic `fields` still set or remove `blocked-by`, bypassing the not_found, own-id and duplicate-id checks? (crates/vault-mcp/src/service.rs:260)
   unclear: R-3.3.78 says blockers are added and removed by id: an unknown id is `not_found`, the task's own id and a duplicate id are `invalid_input`, and nothing is written. `fields` is a generic token map with no special handling for `blocked-by`. So `fields: {"blocked-by": "t-zzzz"}` or `{"blocked-by": "<own id>"}` writes the token with none of those checks, and Set probably replaces an existing blocker rather than adding one. The spec doesn't say whether this is an intended low-level escape (R-3.1.70 allows missing blockers in files) or a hole in the contract. The answer decides whether agents can create the links the new checks are meant to prevent.
   - option: Leave it (current behaviour): `fields` writes `blocked-by` as any token, unchecked
   - option: Refuse `blocked-by` in `fields` with invalid_input pointing at add_blocked_by and remove_blocked_by
   - option: Route `fields` `blocked-by` values through the same checks as add_blocked_by
   recommended: Refuse `blocked-by` in `fields` with invalid_input that names add_blocked_by and remove_blocked_by. That keeps a single checked path for blockers and also removes the stale-`has` interaction.

**Answer (owner, 2026-12-21):** Refuse `blocked-by` in `fields` with invalid_input that names add_blocked_by and remove_blocked_by. That keeps a single checked path for blockers and also removes the stale-`has` interaction.

### Claims

**Q8.** [vault-core-session] Renaming or moving the note ends a standing claim (instance lost, release no longer takes off the assignee the claim added) (crates/vault-core/src/session/claims.rs:213)
   unclear: `standing_claim` lists history only for `path` (`ChangeRecord::touches` also matches the rename's `from`). It returns None as soon as a later record's `path` differs, so a rename record of the whole note ends the claim. Under the new path, no claim note exists at all. The consequences: the same agent instance claiming again is refused as `held` (with no standing claim, an agent is never `mine`, ops/claim.rs:228). A release no longer takes off the `@assign` that an `unassigned`-mode claim added (`unassign` comes only from the standing claim). The chip loses its instance and since. With `statuses = []`, the hold disappears entirely. R-3.3.79 says the claim stands while "every later version of its note" keeps the task as the claim left it. It does not say whether the note at a new path (a rename, or a move into a project folder, which the decision 2026-11-27 renames-keep-project-keys treats as the same note) is still 'its note'. The code comment covers only a task moved to another note.
   - option: Current: a rename or move of the note ends the standing claim, as a task moved to another note does
   - option: Follow the note across renames and moves of the whole note, so the claim stands under the new path; a task moved to another note still ends it
   recommended: Follow the note across renames and moves of the note as a whole: carry on along the rename record's `path`, and look up claim notes by task id across the note's former paths. A task moved to another note still ends the claim.

**Answer (owner, 2026-12-21):** Follow the note across renames and moves of the note as a whole: carry on along the rename record's `path`, and look up claim notes by task id across the note's former paths. A task moved to another note still ends the claim.

**Q9.** [vault-core-format] Without statuses, a claim by the app's person (no handle) writes nothing to the line, and only closing the task ends it (crates/vault-core/src/ops/claim.rs:190)
   unclear: With `statuses = []`, a claim by `Claimant { by: None, .. }` (the local app's "Take this", or `allmend claim` without `--as`) plans `status: None, assign: None`. It writes at most an `@id`, plus a claim note in history. `still_stands` then checks only `task.status == Open`, because there is no claim status and no claimant to stay assigned. So any later edit of the task (retitling it, assigning someone else, setting a date) leaves the claim standing. Every agent is refused with `held by someone (nobody is assigned)` until a person releases it or the task is closed. Nothing in the file shows the hold. R-3.3.79 says a person's edit in between ends a standing claim, but its test (keeps the task open, in the claim status, with the claimant assigned) cannot fail for an anonymous claimant in a vault without statuses. The no-status claim is itself assumed (2026-11-29, not confirmed), and the spec does not say how it applies to a claimant without a handle.
   - option: Current: the claim is allowed and stands until the task is closed or released, with nothing shown in the file
   - option: Refuse a claim by a person without a handle when the vault has no statuses (there is nothing to write)
   - option: Let any change to the task's line or description after the claim end a standing claim that has no claimant
   recommended: Let any change to the task's line or description after the claim end a standing claim that has no claimant. That keeps R-3.3.79's rule that a person's edit in between ends a standing claim, and the hold can no longer outlive every visible change.

**Answer (owner, 2026-12-21):** Let any change to the task's line or description after the claim end a standing claim that has no claimant. That keeps R-3.3.79's rule that a person's edit in between ends a standing claim, and the hold can no longer outlive every visible change.

**Q10.** [vault-core-session] Does the 'any change ends a claim without a claimant' rule also apply when the vault has statuses? (crates/vault-core/src/session/claims.rs:85)
   unclear: `Standing::on` ends a claim without a claimant at any change to the task's line, whatever the vault's statuses are. The spec gives the reason in a parenthetical: a person without a handle 'writes nothing to the line without statuses'. With statuses the claim does write the claim status, so the line still shows the claim. Take a default vault: the local app's person (no handle) claims a task, then sets its due date. The task is still held because it shows the claim status, but history's standing claim has ended, so the hold loses `since` (the 'held since' shown in refusals and in the panel), and the release decides with no standing claim. It is not clear whether the assumption was meant only for `statuses = []`.
   - option: Current: any change to the task ends a claim without a claimant, with or without statuses
   - option: Only without statuses (statuses = []); with statuses the claim status on the line keeps it standing as for any claimant
   recommended: Apply the signature rule only when the vault has no claim status (`rules.claim_status.is_none()`), and say so in R-3.3.79's assumption.

**Answer (owner, 2026-12-21):** Apply the signature rule only when the vault has no claim status (`rules.claim_status.is_none()`), and say so in R-3.3.79's assumption.

**Q11.** [vault-core-sync] A claim that changes nothing in the file is counted as server-confirmed without reaching the server, so two devices can both win (crates/vault-core/src/sync/confirm.rs:83)
   unclear: The decision says that when a claim changes nothing in the file (a vault without statuses, the claimant already assigned), its record carries only the history note, with equal before and after hashes. In `push_one`, `local_changes` then finds no op for the path, and the code returns `Ok(true)` with the comment 'The file already is what the server has ... committed'. Instances `one` on device A and `two` on device B of `agent:claude` both claim the same task in such a vault: each pull shows nothing held, each claim writes only a local note, each 'commits' without a push, and both get Claimed. R-3.4.30 says two devices never both win. The instance lives only in each device's history, so the server cannot settle it. The spec and the decision do not say what should happen here.
   - option: Current: counted as confirmed with no push; two devices can both win
   - option: Document as a known limit in R-3.4.30
   - option: Refuse or require a file change (e.g. always set a claim status) for server-confirmed claims
   recommended: Recommended: document it as a known limit in R-3.4.30 and 04-sync 'Claims' (a claim that changes nothing in the file is confirmed only in its own folder), and have `push_one` say so through its return value instead of claiming a commit. The alternative is to refuse server-confirmed claims that do not change the file.

**Answer (owner, 2026-12-21):** Recommended: document it as a known limit in R-3.4.30 and 04-sync 'Claims' (a claim that changes nothing in the file is confirmed only in its own folder), and have `push_one` say so through its return value instead of claiming a commit. The alternative is to refuse server-confirmed claims that do not change the file.

**Q12.** [vault-core-sync] A confirmed release that changes nothing in the file is always put back, so that claim can never be released while a server is set (crates/vault-core/src/sync/confirm.rs:70)
   unclear: The diff makes `Pushed::Nothing` put back every confirmed write whose file has nothing to push and fail it with `SyncError::Unconfirmed`. `claim_for_server` only stops this for claims. Releases have no matching guard. `decide_release` (ops/claim.rs:324) writes `remove_status: rules.claim_status.is_some()` and `unassign` only when the standing claim set `assigned`. So in a `statuses = []` vault, releasing a standing claim that assigned no one writes only a Release note. Several kinds of claim are like that: a claim made before this change (the old `push_one` counted these as committed), a claim made before a sync server was set up, or a claim made while statuses were configured and later removed. In each case `push_one` finds no ops and returns `Nothing`. `put_back` then calls `claim_before` and turns the note back into the Claim, and MCP `release` returns `sync_error` with "nothing was claimed or released". Every retry ends the same way, so the hold stays until it goes stale. Nobody else can see the claim either: it lives only in this device's history and never reached the server, so refusing the release protects no one. SPEC R-3.4.30 (line 1481, assumed 2026-11-29, not confirmed) says only that "a confirmed write whose file has nothing to push is never counted as committed". It was written about claims, and nothing in the spec, decisions or open question vault-core-sync#4 covers a release in this state. No test covers it either.
   - option: Current: a release with nothing to push is put back (the claim stands again) and fails with sync_error, so the claim cannot be released while a server is set
   - option: Let a release with nothing to push count locally: write its Release note, since the claim it ends never reached the server either
   - option: Refuse such a release before writing, with a reason telling the user how to clear the claim (for example add statuses, or release without a server)
   recommended: Option 2: a release whose file has nothing to push counts locally. The claim it ends was only ever local, so ending it locally cannot let two devices both win. Record it as part of question vault-core-sync#4 and add a test: in a `statuses = []` vault with a standing unassigned claim, a confirmed release ends the hold.

**Answer (owner, 2026-12-21):** Option 2: a release whose file has nothing to push counts locally. The claim it ends was only ever local, so ending it locally cannot let two devices both win. Record it as part of question vault-core-sync#4 and add a test: in a `statuses = []` vault with a standing unassigned claim, a confirmed release ends the hold.

### History: Restore and confirming merges

**Q13.** [vault-core-session] Restore after the note was renamed or moved recreates it at the old path, and the feed offers Restore forever (crates/vault-core/src/session/overwrites.rs:117)
   unclear: Here is the sequence. Sam adds a line to Plan.md. Within 10 minutes an agent writes Plan.md from a stale copy, and the feed flags that write. Sam then renames the note to Projects/Plan.md and clicks Restore. `restore` uses `record.path` (Plan.md), so `self.vault.read(&path)` returns None and `restore_text("", &theirs, "", ctx)` writes the whole pre-overwrite version as a new Plan.md. The renamed note does not get the line back, and the vault now holds a duplicate note. `overwrite_of` also reads `self.notes.get(&r.path)`, which is "" after the rename, so `restored` is never true and the band keeps offering Restore. R-3.10.32 says the edit is merged "onto the note's current text" and history already follows notes across renames (`History::note_lineage`, R-3.3.79). But neither the spec nor the decisions say what Restore does once the note has a new path.
   - option: Current: restore at the record's original path, recreating the note there
   - option: Follow the note forward across renames and moves (the reverse of note_lineage) and merge onto it at its current path
   - option: Refuse with `conflict` ("the note was moved since") and show no Restore for that entry
   recommended: Follow the note forward across whole-note renames and moves to its current path, both for `restore` and for `overwrite_of`'s `restored`. Refuse with `conflict` only when the lineage ends in a delete.

**Answer (owner, 2026-12-21):** Follow the note forward across whole-note renames and moves to its current path, both for `restore` and for `overwrite_of`'s `restored`. Refuse with `conflict` only when the lineage ends in a delete.

**Q15.** [vault-core-vault-history] The confirming merge and Restore replay the writer's own in-between edits, which flags a write that kept the other author's change and makes Restore bring back text the writer removed on purpose (crates/vault-core/src/history/overwrite.rs:148)
   unclear: `confirmed` and `restore_text` merge base -> theirs, where base is the before-version of the earliest flagged change and theirs is the write's before-version (as R-3.10.32 says). That range also contains every unflagged change in between, including the writer's own. Example: Sam adds task `B @id(t-bbb1)` at 14:00. The agent adds a line `Y` at 14:02. At 14:04 the agent gives B a priority (keeping Sam's change in another form) and deletes its own `Y`. `overwritten` puts `Y` down to the agent's own change, which is not flagged. It flags Sam's change because B's line changed. `confirmed(v0, v2, v3)` then re-adds `Y` from the base -> before side, so the result differs from `after` and the write is flagged. R-3.3.81 says this case is none: the change was kept in another form, and a writer is never flagged for text it added last. Pressing Restore re-inserts `Y`, which the agent deleted deliberately. The feed's `restored` check has the same issue: it stays false until `Y` is back. The spec gives the base -> theirs range for both checks, and it also says the writer's own text is never counted, so the two rules conflict here.
   - option: Keep the current range (base -> theirs, which includes the writer's own and other unflagged in-between changes)
   - option: Confirm and restore only the flagged changes' own edits: merge each flagged change's before -> after (or base -> theirs with the writer's own later edits taken out) onto the write's after-version / the current text
   - option: Keep base -> theirs for Restore, but confirm a flag only when the merge result differs from `after` in lines the flagged changes added
   recommended: Option 2: confirm and restore only the flagged changes' own edits, so a writer's removal of its own text never confirms a flag and Restore never brings it back. Amend R-3.3.81 and R-3.10.32 to match, and add a regression test for the scenario above.

**Answer (owner, 2026-12-21):** Option 2: confirm and restore only the flagged changes' own edits, so a writer's removal of its own text never confirms a flag and Restore never brings it back. Amend R-3.3.81 and R-3.10.32 to match, and add a regression test for the scenario above.

### Outcome lines

**Q14.** [vault-core-format] A new Outcome line written after a description that ends in a table or quote becomes part of that table or quote (crates/vault-core/src/format/outcome.rs:121)
   unclear: `outcome_edit` inserts `Outcome: …` directly after the last description line above the first subtask. Two cases change how the note renders. If that line is a table row (`  | 1 | 2 |`), GFM and pulldown-cmark, which vault-core uses with ENABLE_TABLES, read the following non-blank line as another table row. If it is a quote (`  > context`), the new line is a lazy continuation of the quote's paragraph. vault-core's own `outcome()` still reads it back, because it looks only at lines, so the read-back check passes. But the parse's `blocks` (R-3.1.64/R-3.1.69) now include the Outcome inside the table or quote: the app's live view draws it as a table cell or quoted text, and so does any other editor. That contradicts 01-vault-format's 'any editor shows it'. The spec says where the line goes but not what happens when it would join the block above, and the fix changes what the user sees in their file.
   - option: Keep the current behaviour: insert right after the description; the Outcome may render inside a table or quote
   - option: Put a blank line before the Outcome when the line above is in a table or block quote (the parse's `blocks` says so)
   - option: Refuse as `invalid` when the Outcome would join a table or quote, i.e. add 'blocks unchanged' to the read-back check
   recommended: Put a blank line before the Outcome when the line above is in a table or block quote (the parse's `blocks` says so), and add 'blocks unchanged apart from the new line' to the read-back check.

**Answer (owner, 2026-12-21):** Put a blank line before the Outcome when the line above is in a table or block quote (the parse's `blocks` says so), and add 'blocks unchanged apart from the new line' to the read-back check.

**Q16.** [vault-core-format] A line outside the item right below the description makes the whole completion fail, instead of the Outcome being separated by a trailing blank line (crates/vault-core/src/format/outcome.rs:163)
   unclear: The new `descriptions_kept` check refuses an Outcome when a non-indented line directly follows the description and the new line would take it in as a lazy continuation. This happens after a table (`- [ ] Q\n  | a |\n  | - |\nParagraph`), after a rule (`  ---`) or after a closing fence. `ops::task::complete` propagates the error with `?`, so `allmend done <id> --outcome ...` or MCP `complete_task` with `outcome` also does not mark the task done. The user gets `invalid` for a note layout they cannot easily see as the cause. SPEC R-3.1.71 marks this refusal `(assumed 2026-11-29, not confirmed)`, and no decision covers it. A blank line after the inserted line would keep `Paragraph` out of the item, at the cost of one more inserted line.
   - option: Refuse with `invalid`, so the completion is not written either (current behaviour)
   - option: Add a blank line after the Outcome when the line below would otherwise be taken in, and write it
   - option: Refuse only the Outcome, still complete the task, and report the Outcome as not written
   recommended: Insert a blank line after the Outcome when the next line is non-blank and outside the item, so the Outcome is written and the completion goes through. Record this in R-3.1.71.

**Answer (owner, 2026-12-21):** Insert a blank line after the Outcome when the next line is non-blank and outside the item, so the Outcome is written and the completion goes through. Record this in R-3.1.71.

### App UI

**Q2.** [app-ui] Files dropped onto a note or file row inside an open folder are added to the top level, not that folder (app/src/shell/notes/NotesTree.tsx:617)
   unclear: Only folder rows and the `.tree` container get `dropProps`. Rows are drawn flat, so a note or file row shown indented under the open folder `Work` has no drop handler, and the drop bubbles to `dropProps(root)`. Files dragged from the file manager onto `Work/Plan` are written to the vault's root, and a dragged row is moved there. R-3.6.64 says "onto a folder row, or onto the tree outside any folder (the top level)". It does not say whether a row that is visually inside a folder counts as outside any folder. With OS drops this now decides where new files land on disk.
   - option: Current: a drop on any non-folder row goes to the tree's top level
   - option: A drop on a note or file row goes to that row's folder (`row.parent ?? root`)
   - option: A drop on a note or file row is not a drop target (no-op)
   recommended: A drop on a note or file row goes to that row's folder (`row.parent ?? root`), which matches what the indentation shows. Record it in R-3.6.42/R-3.6.64.

**Answer (owner, 2026-12-21):** A drop on a note or file row goes to that row's folder (`row.parent ?? root`), which matches what the indentation shows. Record it in R-3.6.42/R-3.6.64.

**Q4.** [app-ui-tasks] A printed list narrowed by 'Assigned to' does not say it is narrowed (app/src/shell/views/TaskSection.tsx:100)
   unclear: The print header gives the list's name, vault and status choice (R-3.6.52), but not the new 'Assigned to' choice (R-3.6.68). With Inbox narrowed to 'sam' or 'Unassigned', the paper says 'Inbox · To do' and lists only some of the tasks, so a reader takes it for the whole list. The screen empty state has the same gap: a choice that matches nothing shows the list's normal 'nothing here' text. Neither R-3.6.52 nor R-3.6.68 says whether the assignee choice is named.
   - option: Leave it as it is: print and empty state say nothing about the Assigned to choice (current behaviour)
   - option: Name the choice in the print subtitle next to the status (e.g. 'To do · Assigned to sam'), and give the empty state its own text while a choice narrows the list
   - option: Name it only in print
   recommended: Name the choice in the print subtitle next to the status, and give the empty state its own text while a choice narrows the list.

**Answer (owner, 2026-12-21):** Name the choice in the print subtitle next to the status, and give the empty state its own text while a choice narrows the list.

**Q17.** [app-ui-tasks] 'Use in your sandbox' promises 'The agent sees this vault and nothing else on your computer', but the sandbox is the user's own and the app doesn't enforce it (app/src/shell/views/ConnectDialog.tsx:387)
   unclear: The sandbox choice's detail (`connect.how.sandbox.detail`, all 12 locales) states as a fact that the agent sees only this vault. Under decision 2026-11-29-sandboxed-agents-mean-bring-your-own-sandbox, the app generates no sandbox. It only shows three copyable steps (R-3.6.80), and what the agent sees depends on how the user builds and mounts their container or VM. The project rule 'Claims match the code' allows copy to claim only what is built. Neither R-3.6.80 nor the proposal fixes this wording, and changing user-visible copy is the product owner's call.
   - option: Keep the current wording (the agent sees this vault and nothing else)
   - option: Word it as what the steps set up, e.g. 'Steps to run the agent in your own sandbox with only this vault mounted'
   - option: Keep the claim but make it conditional, e.g. 'Set up so the agent sees only this vault'
   recommended: Word it as what the steps set up (the second option), and update the 12 catalogues.

**Answer (owner, 2026-12-21):** Word it as what the steps set up (the second option), and update the 12 catalogues.

### Connect in the desktop shell

**Q18.** [app-shell] A symlinked config file or shell profile is replaced by a regular file on Connect, Disconnect, Undo and 'Use allmend in my terminal' (app/src-tauri/src/connect/engine.rs:631)
   unclear: write_atomic renames a temp file over `file`. If `~/.zshrc`, `~/.codex/config.toml` or `~/.cursor/mcp.json` is a symlink (GNU stow, yadm, Nix home-manager, a dotfiles repo), the rename replaces the link itself with a regular file. The dotfiles repo stops receiving changes, and home-manager's next activation refuses to clobber the file. Undo also restores a regular file, not the link. The spec (R-3.6.76, R-3.6.81) covers atomicity and permissions but not symlinks. The vault's symlink decision (2026-11-27-paths-through-a-symlink-are-refused) covers vault files only, not other apps' files. The choice is user-visible and changes the user's own files.
   - option: Current: replace the symlink with a regular file holding the edited content
   - option: Write through the link: resolve it and replace the target atomically, keeping the link
   - option: Refuse a symlinked file and offer Copy setup (or show the block for the terminal option)
   recommended: Recommended: resolve the link and write the target atomically in the target's own folder (backup beside the target), so the link stays a link. If the target isn't writable (a Nix store path), fall back to Copy setup with reason `unreadable`.

**Answer (owner, 2026-12-21):** Recommended: resolve the link and write the target atomically in the target's own folder (backup beside the target), so the link stays a link. If the target isn't writable (a Nix store path), fall back to Copy setup with reason `unreadable`.

**Q20.** [app-shell] A connections.json that can't be read or parsed is treated as empty and overwritten on the next Connect (app/src-tauri/src/connect/engine.rs:615)
   unclear: `Records::load` returns no records on any read error (permissions, a file locked by sync software) or parse error. Examples: a hand edit with a trailing comma, a newer app version's record with a field this build can't parse, or `connected_at` in another format. The next Connect, Disconnect or Undo that changes the list then saves, overwriting the file. Every other connection's record is lost, with its Undo, its Disconnect and the knowledge of which entries in other apps' files are ours. The code comment calls this deliberate ("a damaged record only loses what Disconnect knows"), but neither R-3.6.77 nor a decision says so. Saving also forces `version: 1`, and unknown fields a newer version wrote are dropped. This matters because the record is the only way back for edits in other apps' files.
   - option: Keep it: a damaged or unreadable file reads as empty and is overwritten (current behaviour)
   - option: Keep the damaged file: move it aside to connections.json.damaged-<time> before the first save, and show a notice
   - option: Refuse to change anything (Connect, Disconnect, Undo) while connections.json can't be read, and say so in Settings → Agents
   - option: Also refuse a file whose version is newer than this build knows
   recommended: Move a damaged file aside before saving (option 2), and treat an unreadable file (an IO error other than NotFound) or a newer version as "can't change connections now" (options 3 and 4). Record the choice in R-3.6.77.

**Answer (owner, 2026-12-21):** Move a damaged file aside before saving (option 2), and treat an unreadable file (an IO error other than NotFound) or a newer version as "can't change connections now" (options 3 and 4). Record the choice in R-3.6.77.

**Q21.** [app-shell] Disconnect of a record whose row this build doesn't know reports 'gone' and drops the record, without looking at the other app (app/src-tauri/src/connect/engine.rs:1517)

**Answer (owner, 2026-12-21):** Look at the other app's config first. If it still holds the connection and this build can't remove it safely, keep the record and say it must be removed in that app or with a newer Allmend; drop the record only when the other app no longer has it (owner's choice).

### Real agent CLIs in CI

**Q19.** [app-shell] E5: the real-CLI tests for Claude Code, Gemini CLI and OpenClaw always skip in the gate, because nothing installs those CLIs (app/src-tauri/tests/connect_cli.rs:22)
   unclear: Should the gate install the real agent CLIs, and which ones? CI is the only place the command rows' arguments (targets.rs) are checked against the real programs, but most of these CLIs are proprietary, which runs into the licence policy and adds supply-chain surface.
   - option: Keep today's behaviour: the real-CLI tests skip wherever a CLI isn't installed, CI included
   - option: Install only Claude Code and Copilot CLI, pinned, in CI only (the workflow, not package.json), with a licence exception for them, and set CONNECT_CLIS=required in CI so those tests fail instead of skipping
   - option: Install all five CLIs, pinned through mise, with licence exceptions, and require them in CI
   recommended: Install only Claude Code and Copilot CLI, pinned, in CI only, with a licence exception for them, and set CONNECT_CLIS=required in CI so those tests fail instead of skipping

**Answer (owner, 2026-12-21):** Install only Claude Code and Copilot CLI, pinned, in CI only (the workflow, not package.json), with a licence exception for them, and set CONNECT_CLIS=required in CI so those tests fail instead of skipping (owner's choice of the recommended option).

### Asked after the first 21 (same day)

**Q22.** [app-ui-editor] "One agent" options show only the display name, sorted by handle: two agents with the same label, or a label that matches another agent's name, can't be told apart (app/src/shell/changes/ChangesView.tsx:204)
   unclear: R-3.3.88 lets a label be any one-line text, so `bot` labelled "Claude" and `claude` both appear as "Claude (agent)" in the filter. The options are also sorted by handle, so the displayed labels can look unordered. The Agents page solves the first problem by showing the handle `agent:<name>` when a display name hides it (R-3.6.82). R-3.6.83 says only "by its display name" and doesn't say how to tell clashing labels apart or how to order the options. Picking the wrong agent here would show (and let the user undo) the other agent's changes.
   - option: Current: label only, sorted by handle
   - option: Add the handle only when labels clash, sort by shown label (locale collation)
   - option: Always show the handle beside the label
   recommended: Add the handle to an option only when its shown label clashes with another option's ("Claude (agent) · agent:bot"), and sort the options by their shown text with the locale's collation.

**Answer (owner, 2026-12-21):** Add the handle to an option only when its shown label clashes with another option's ("Claude (agent) · agent:bot"), and sort the options by their shown text with the locale's collation.

### A bug the owner reported the same day

**Tables:** "in the visual editor of tables, it seems when cursor is outside table, it is not possible
to click into the last row, nor last column of a table to edit. I have this after creating a 3x3
table, then adding a row and a column (could also be the column/row add?)" (product owner,
2026-12-21). Fixed by task 09, with a regression test.

## Build steps

One task per area above (docs/tasks/review-answers-2026-12-21/). Each reads its questions here and
the unit's history (`discipline review show <unit>`), builds the answer with a test that fails
without it, and updates the spec text the question names.

## Built
