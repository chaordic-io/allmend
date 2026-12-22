# Assumptions: Answers to the 22 open review questions (owner, 2026-12-21)

Proposal: [docs/proposals/review-answers-2026-12-21.md](../proposals/review-answers-2026-12-21.md) · its tasks: `discipline tasks list --proposal review-answers-2026-12-21`

<!-- Questions the spec didn't settle while the proposal was built. Each was built on the recommended option
(ticked), unless it is marked blocking. To answer, tick the question: with the ticked option unchanged it
confirms what was built; tick another option instead (and untick the built one), or "Other:" with a few
words, to have it changed. Agents process answered questions into decisions and move them to Settled.
Reference: /discipline:working, "Deciding, assuming, asking". -->

## Open

- [ ] **A1. Does the owner's Q1 answer (2026-12-21, allow) replace the danglingLink refusal the owner confirmed on 2026-12-08?** — built (task review-answers-2026-12-21/01 · docs/SPEC.md R-3.10.25; crates/vault-core/src/session/file_ops.rs check_links_kept)
  Q1 was raised against the older code (file_ops.rs:389). The 2026-12-08 confirmation and the 2026-12-21 answer conflict; the 2026-12-21 decision says each question takes its written answer.
  - [x] Yes: the later answer wins, so dangling links are repaired and the danglingLink kind is removed _(recommended, built)_
  - [ ] No: keep refusing with danglingLink and treat the Q1 answer as a duplicate of the earlier question
  - [ ] Other:

- [ ] **A2. Which fields does the linkTakenOver refusal carry?** — built (task review-answers-2026-12-21/01 · crates/vault-core/src/session/error.rs Refusal::LinkTakenOver; docs/SPEC.md R-3.10.3)
  The proposal gives `linkTakenOver { note, link }` only as an example ('e.g.'). Adding the current target later is a compatible extension.
  - [x] { note, link }: the note's path and the link's target as written, as in the proposal's example _(recommended, built)_
  - [ ] { note, link, target }: also the path the link points at now
  - [ ] Other:

- [ ] **A3. Does a cycle that only a closed task's blocker closes still warn `blocker-cycle` on its open tasks? Example: A is open and blocked by B; B is done and blocked by A.** — built (task review-answers-2026-12-21/02 · docs/SPEC.md R-3.1.70 (line 700, marked assumed 2026-12-22); crates/vault-core/src/lint/blockers.rs lint_blockers)
  The Q6 answer says to warn on 'open tasks of a cycle', and gives the reason that a closed task's blockers affect nothing (R-3.2.34). If B's blocker counts for nothing, the cycle is already broken, and A is not blocked either.
  - [x] No: a closed task's `@blocked-by` makes no edge, so such a cycle warns nothing until that task is reopened (built) _(recommended, built)_
  - [ ] Yes: find cycles over every task and warn on the open tasks in them
  - [ ] Other:

- [ ] **A4. Q11: does the owner's 2026-12-21 answer (document a known limit; refusing was the alternative) replace the refusal of claims that change nothing in the file when a server is set (`unconfirmable`, confirmed 2026-12-08)?** — built (task review-answers-2026-12-21/03 · docs/SPEC.md R-3.4.30 (new 'A known limit' paragraph); docs/spec/04-sync.md 'Claims'; crates/vault-core/src/session/claims.rs claim_for_server doc; crates/vault-core/src/sync/tests/confirm.rs r_3_4_30_a_claim_that_changes_nothing_in_the_file_is_held_only_in_its_own_folder)
  Q11 was asked before the refusal was built; Q12, asked later, takes the refusal as given. Keeping it is the safer reading of R-3.4.30 ('two devices never both win'). Task 01's A1 took the later answer in a similar conflict, so the owner may want the other option.
  - [x] Keep the refusal and document the limit for what is left of it: a claim made without the server stands only on its own device, and another device's claim that changes the file wins there too. push_one already reports Pushed::Nothing rather than a commit (built) _(recommended, built)_
  - [ ] Follow the answer's words: remove the unconfirmable refusal and let such claims count only on their own device, so two devices can both win with a server
  - [ ] Other:

- [ ] **A5. After the check, the bases are cleared, so a failed first round or a server change during the link leads to a merge with an empty base and duplicated text** — built (crates/vault-core/src/sync/client.rs:463)
  Review (behaviour): A link's first round can fail after the check passed (offline, or another device pushes in between). Nothing settles what later rounds should do with a file that has no base yet and has come to differ from the server's copy. Merging it would keep both texts twice. Refusing it stops the runner with an error until the user sorts it out.
  - [x] Until a round of the link finishes, every pull repeats the check (a `linking` marker in state.json). A file that has no base and differs stops the round with SyncError::Differ, nothing is written, and the round's error lists the files. _(recommended, built)_
  - [ ] Leave the link's later rounds alone and merge against an empty base (the old behaviour, which duplicates text, R-3.4.10).
  - [ ] Keep both versions as a conflict callout or conflict copy instead of refusing.
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/client.rs", "lens": "behaviour", "title": "After the check, the bases are cleared, so a failed first round or a server change during the link leads to a merge with an empty base and duplicated text", "unit": "vault-core-sync"} -->

- [ ] **A6. In the Q15 fallback, what happens to a change of the writer's that a flagged change built on, so that undoing it would need a conflict callout or a winner rule?** — built (task review-answers-2026-12-21/04 · crates/vault-core/src/history/overwrite.rs without_writers_own; docs/SPEC.md R-3.3.81 (marked assumed 2026-12-22, not confirmed))
  The owner chose 'base -> theirs with the writer's own later edits taken out' but did not say what to do when an undo clashes with the other author's edit on the same line. Leaving it in keeps 'never lose an edit', but in that one case some of the writer's text can come back.
  - [x] Leave it in the fallback range (skip that undo), so none of the other author's text is lost _(recommended, built)_
  - [ ] Undo it anyway and take the merge's pick
  - [ ] Drop the flag or refuse Restore for that entry
  - [ ] Other:

- [ ] **A7. In the Q15 fallback, are only the writer's own changes in between taken out, or every unflagged change in between?** — built (task review-answers-2026-12-21/04 · crates/vault-core/src/history/overwrite.rs without_writers_own)
  Changes in between by other actors were not removed by the write (or they would be flagged), so the current text already has them and replaying them does nothing.
  - [x] Only the writer's own (the owner's chosen option names them) _(recommended, built)_
  - [ ] Every unflagged change in between, from any actor
  - [ ] Other:

- [ ] **A8. The `linking` marker is cleared only when a round ends with no changes left, so a viewer that has local changes never finishes the link** — built (crates/vault-core/src/sync/client.rs:654)
  Review (behaviour): R-3.4.34 (assumed 2026-12-22) says a link's check lasts until one of its rounds finishes. It does not cover a viewer, whose rounds can never finish, so its link check would refuse every pull for good. The existing tests pin that a file which comes to differ after the link's pull stops a non-viewer's rounds, so the check could not simply end after the first pull.
  - [x] A round refused as read-only (a viewer, R-2.2) ends the link with the pull that came before the refusal; every other client keeps the check until a round finishes _(recommended, built)_
  - [ ] End every link once its first pull has brought the server's files, whatever the role (this changes the pinned behaviour of R-3.4.34)
  - [ ] Refuse to link a folder that has files of its own when the account is a viewer
  - [ ] Other:
  <!-- review: {"file": "crates/vault-core/src/sync/client.rs", "lens": "behaviour", "title": "The `linking` marker is cleared only when a round ends with no changes left, so a viewer that has local changes never finishes the link", "unit": "vault-core-sync"} -->

- [ ] **A9. Which empty text shows when an "Assigned to" choice leaves a list empty while it is on Done?** — built (task review-answers-2026-12-21/06 · app/src/shell/views/TaskSection.tsx (the empty-state branch); docs/SPEC.md R-3.6.68)
  Q4's answer says to give the empty state its own text while a choice narrows the list, but doesn't say how that combines with the Done status.
  - [x] The "Assigned to" empty state wins whenever a choice narrows the list, Done included _(recommended, built)_
  - [ ] Done keeps its own empty text ("Nothing done here yet"), and the "Assigned to" text shows only in To do and All
  - [ ] Other:

- [ ] **A10. What wording does the narrowed print and empty state use?** — built (task review-answers-2026-12-21/06 · app/src/i18n/locales/*.json (tasks.assign.to, toMe, toNone, tasks.emptyAssigned, tasks.emptyAssignedBody))
  The answer gives only the example 'To do · Assigned to sam'. The other forms and the empty-state copy are my wording, written for each locale.
  - [x] Print: "Assigned to {name}" / "Assigned to me" / "Unassigned" after the status. Empty state: title "No tasks for this choice", body "“Assigned to” is set to “{choice}”, so this list shows only some of its tasks. Choose “Anyone” to see them all." _(recommended, built)_
  - [ ] Show the option text alone in print ("To do · sam")
  - [ ] Other:

- [ ] **A11. Q18: what reason should Copy setup give when a symlinked config's target can't be written (for example the Nix store): the existing `readOnly` or the answer's literal `unreadable`?** — built (task review-answers-2026-12-21/07 · docs/SPEC.md R-3.6.76; app/src-tauri/src/connect/mod.rs (copy reason) and engine.rs refuse_read_only)
  The answer's point is to fall back to Copy setup, and the code already does. `readOnly` describes the case more accurately than `unreadable`, which the app keeps for a loop or a file it can't read.
  - [x] Keep `readOnly` (built and confirmed 2026-12-08; the app says the file is read-only) _(recommended, built)_
  - [ ] Switch to `unreadable` as the recommendation's wording says
  - [ ] Other:

- [ ] **A12. Q21: how does the shell tell that the other app 'no longer has' a connection on a row this build doesn't know?** — built (task review-answers-2026-12-21/07 · app/src-tauri/src/connect/engine.rs unknown_row_gone; docs/SPEC.md R-3.6.77)
  Without the row, this build knows neither the file's format nor the table the entry sits in. The substring check is cautious and keeps the record whenever it can't tell. Recorded as technical decision 2026-12-22-an-unknown-connection-row-is-judged-gone-only-by-a-missing-f.
  - [x] Gone only when the recorded file is missing (not a dangling link) or doesn't contain the server name (a plain ASCII name) anywhere; otherwise kept _(recommended, built)_
  - [ ] Parse the file with a format guessed from its extension and look for the key
  - [ ] Never drop it: always keep the record (the behaviour before)
  - [ ] Other:

- [ ] **A13. Q21: when the check finds the connection gone, should the record be dropped at once, or only listed as gone until the user acts?** — built (task review-answers-2026-12-21/07 · app/src-tauri/src/connect/engine.rs state() and disconnect(); app/src/shell/views/AgentsSection.tsx)
  This matches how known rows treat a key that is gone. It also means reading the list never writes connections.json.
  - [x] List it as gone (Forget offered, as for a known row whose key is gone); Disconnect through the engine drops it _(recommended, built)_
  - [ ] Drop it silently while the list is read
  - [ ] Other:

- [ ] **A14. Upload that fails before its first round reaches the server leaves an empty server vault behind, and a retry makes a second one** — built (app/src-tauri/src/sync/mod.rs:662)
  Review (behaviour): sync_upload calls POST /vaults (create_vault) and then first_sync. If the first round fails before it reaches the server (network drop, server 5xx, certificate changed), first_sync returns the error and, as R-3.4.34 says, writes no remote.json. The server vault created a moment earlier stays, empty and unlinked. Retrying Upload creates another vault with the same name, so the account's vault list collects empty duplicates the user has to remove by hand. docs/proposals/app-sync.md §3.2 entry 1 says 'creates the server vault, then the shell writes remote.json and runs the first round', which differs from the spec's 'written once that round reached the server'. Neither covers the failed case.
  - [x] Write remote.json for Upload right after POST /vaults and let the runner finish the first round. The new server vault is empty, so the link check can't refuse, and a failed upload then just shows offline with its pending files instead of leaving orphans. _(recommended, built)_
  - [ ] Current: leave the empty server vault; a retry creates another
  - [ ] Write remote.json for Upload right after POST /vaults (the server vault is new and empty, so nothing can differ) and let the runner finish the first round
  - [ ] Delete the just-created server vault (DELETE /vaults/{id}) when Upload's first round fails before reaching the server
  - [ ] Other:
  <!-- review: {"file": "app/src-tauri/src/sync/mod.rs", "lens": "behaviour", "title": "Upload that fails before its first round reaches the server leaves an empty server vault behind, and a retry makes a second one", "unit": "app-shell"} -->

- [ ] **A15. Which releases of Claude Code and Copilot CLI should CI pin?** — built (task review-answers-2026-12-21/08 · .github/workflows/check.yml (Agent CLIs step); deny.toml ci-only lines)
  The owner said "pinned" but named no versions. A release a few days old has had time to be pulled if it was bad. The tests check that the workflow and deny.toml agree.
  - [x] Releases a few days old: claude-code 2.1.353 and copilot 1.0.129, both 2026-12-18 _(recommended, built)_
  - [ ] The newest of the day (claude-code 2.1.355, published hours earlier)
  - [ ] Other:

- [ ] **A16. Where does the licence exception for the proprietary CLIs live, given that neither licence check ever sees them?** — built (task review-answers-2026-12-21/08 · deny.toml)
  cargo-deny only reads the Rust tree and `make app-licences` only reads the npm lockfiles, which never contain these CLIs. licences.ts is also outside this task's paths. An allow-list entry would let shipped packages with those licences pass.
  - [x] Comment lines in deny.toml (`# ci-only: <pkg>@<ver> <licence>`), kept in step with the workflow by a test _(recommended, built)_
  - [ ] An entry in app/scripts/licences.ts EXCEPTIONS
  - [ ] Adding their licences to deny.toml's allow list
  - [ ] Other:

- [ ] **A17. Should the CLIs' dependencies be pinned beyond the exact top-level versions?** — built (task review-answers-2026-12-21/08 · .github/workflows/check.yml)
  The owner ruled out a package.json, so a lockfile with integrity hashes is out. `--before` is the closest substitute.
  - [x] Yes: `--before=<date>` freezes Copilot CLI's loosely pinned detect-libc, and only Claude Code's install script is allowed to run _(recommended, built)_
  - [ ] No: exact top-level versions only
  - [ ] A committed lockfile for the CLIs
  - [ ] Other:

## Settled
