---
title: Bring your own sync, made safe (Dropbox, Syncthing, iCloud Drive, OneDrive, git)
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-03
area: [format, sync]
decisions: [docs/decisions/2026-12-03-release-plan-0-1-0-is-desktop-with-safe-bring-your-own-sync-.md, docs/decisions/2026-12-03-the-device-is-the-computer-s-user-account-and-a-lock-record-.md, docs/decisions/2026-12-03-per-computer-state-from-another-device-is-noticed-and-left-i.md, docs/decisions/2026-12-03-sync-tools-and-their-conflict-copy-names-are-data-and-a-copy.md, docs/decisions/2026-12-03-git-merges-notes-through-allmend-merge-driver-which-writes-o.md, docs/decisions/2026-12-03-dropbox-s-ignore-attribute-is-set-by-itself-only-on-a-new-al.md]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> owner's call. Statements about third-party behaviour cite a source; those marked **(verify)** are
> checked against the primary source (and by the spike, step 1) before the step that implements
> them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Can weadd "make your own sync" safe to the backlog? Write a proposal for it. I think this also
goes to 0.1.0 - then after this, we do Android, iOS + iPadOS, and sync as the next big 0.2.0
batch." (product owner, 2026-12-03)

The question before it: "app sync, does it have any value before we have mobile builds of our
apps? … For desktop only, sync is achievable with git, dropbox etc." (product owner, 2026-12-03)

## Summary

- **The goal:** 0.1.0 is desktop only, with no Allmend sync. People who use two computers will put
  the vault in Dropbox, Syncthing, iCloud Drive, OneDrive or a git repository. That must never lose
  an edit, never stall the app, and never leave stray files that look like notes.
- **Problem 1: per-machine state is in the vault.** `.allmend/local/` holds the write lock and its
  lock folder, the history log, the search index, the PDF text cache, agent presence and claims,
  the read log and the sync state. A sync tool copies all of it between machines. The lock folder
  is the dangerous one: another machine's lock folder arriving can make writers wait, or break a
  lock that is really held. The rest is wasted traffic or conflicts.
- **Problem 2: conflict copies look like notes.** Two machines editing one note produce
  `Note (conflicted copy …).md` (Dropbox), `Note.sync-conflict-….md` (Syncthing), `Note 2.md`
  (iCloud Drive) or `Note-<PC>.md` (OneDrive). A git merge leaves `<<<<<<<` markers in the note.
  Today each of these is just another note, or text in one.
- **The fix, in four parts:**
  1. **Ignore the per-machine state** where the tool allows it: a `.allmend/.gitignore` for git,
     the Dropbox ignore attribute, a Syncthing ignore line. Detect the tools that can't ignore it.
  2. **Notice when per-machine state is being synced**, whatever the tool: a device stamp in
     `.allmend/local/`. Then warn once, with the fix for that tool.
  3. **Conflict copies become conflicts:** the app recognises each tool's copies from a data table,
     shows a conflict card with both versions kept, and offers Merge, Keep this or Keep that.
  4. **git gets our merge:** `allmend merge-driver` for `.gitattributes`, the merge that never
     drops text (R-3.4.4 to R-3.4.10), so `git pull` merges notes and tasks the way sync will.
- **Plus a help page per tool:** how to set it up and what to avoid.
- **Effort:** about 1.5 days, starting with a 2-hour spike that runs each tool's real behaviour
  where possible.

## Assumptions

1. 0.1.0 doesn't move the per-machine state out of the vault folder (§Q1 (a)). It has to stay
   there: the write lock must be in the folder that a sandboxed agent's container shares
   (R-3.3.7, decision 2026-11-30-writers-also-take-a-lock-directory-with-a-lease-…).

## Purpose fit

SPEC §0: plain files the person owns, offline first, on several devices. Until app sync ships
(0.2.0), file sync tools are how people get their vault onto a second machine. "Never lose an
edit" (CLAUDE.md) has to hold there too. No non-goal is touched.

## 1. Current state

- Per-machine state lives under `.allmend/local/`. The spec names these, among others:
  `write.lock` and `write.lock.d/` (R-3.3.7), `history/` (R-3.3.9), `search/` (R-3.2.29),
  `extract/` (PDF text), `agents/` (presence), `reads/`, `activity/`, `probe/`, `sync/` and
  `remote.json`.
- The write lock's folder breaks a lock unchanged for 10 seconds by the waiter's own clock, and
  never compares timestamps from another machine (R-3.3.7). That makes it safe across a VM mount.
  It was not designed for a copy of the folder arriving late from another machine.
- Hidden files (a name or folder starting with `.`) are never listed (SPEC.md:615), so `.git`,
  `.stfolder` and `.dropbox` are already invisible. Conflict copies are not hidden.
- Atomic writes already avoid looking like a delete to sync tools (decision
  2026-11-25-vault-io-cas-writes-with-a-lock-file-and-atomic-exchange.md:54).
- `members.json` and the people list are written one entry per line so git and Syncthing can merge
  them (decision 2026-12-01-person-handles-share-one-case-table-…).
- The merge that keeps both sides (R-3.4.4 to R-3.4.10, conflict callouts, R-3.6.24's conflict cards) exists.
  Today only the sync client uses it.

## 2. Requirements and sources

- **git:** a `.gitignore` applies to the folder it's in and below (gitignore(5)), and
  `.gitattributes` `merge=<driver>` with `[merge "<driver>"] driver = cmd %O %A %B %P` sets a
  custom merge driver (gitattributes(5)) **(verify)**. The driver config lives in `.git/config` or
  the user's git config, not in the repository, so `allmend` offers to set it.
- **Dropbox:** a file or folder is ignored when it has the extended attribute
  `com.dropbox.ignored` = 1 on macOS and Linux, or the stream `com.dropbox.ignored` on Windows
  (Dropbox help, "Ignored files") **(verify)**. Conflict copies are named
  `<name> (<user>'s conflicted copy <date>).<ext>` **(verify)**.
- **Syncthing:** ignore patterns go in `.stignore` at the root of the synced folder, which may be
  above the vault. Conflicts are `<name>.sync-conflict-<date>-<time>-<device>.<ext>` (Syncthing
  docs) **(verify)**.
- **iCloud Drive:** offers no ignore for a folder inside a synced one, apart from a `.nosync` name
  suffix, which we can't use on `.allmend/local` **(verify)**. It makes duplicates as `<name> 2.<ext>`
  **(verify)** and evicts files it hasn't used locally (placeholders) **(verify)**.
- **OneDrive:** no per-folder ignore on personal accounts **(verify)**; conflicts get the
  machine's name appended **(verify)**. It also has files-on-demand placeholders.
- **Google Drive (desktop):** to research in the spike.

## 3. Design

### 3.1 Per-machine state stays out of the sync (where the tool allows)

- `allmend init`, and the app on opening a vault, write `.allmend/.gitignore` containing `local/`
  *(convention: inside `.allmend/`, so the vault root stays the person's)*. This is a vault file
  that only vault-core writes, and an existing one is left as it is.
- **Dropbox:** when the vault is inside a Dropbox folder (found from Dropbox's own `info.json`
  **(verify)**), the app sets the ignore attribute on `.allmend/local` and says so once. §Q2 asks
  whether it may do this without asking.
- **Syncthing:** when a `.stfolder` marker is found at or above the vault, the app shows the exact
  line to add to that folder's `.stignore` (`/<path to vault>/.allmend/local`), with Copy. Editing
  the user's `.stignore` itself is §Q2.
- **iCloud Drive and OneDrive** can't exclude the folder (§2). §Q1 decides what happens there.

### 3.2 Noticing per-machine state from another machine

- `.allmend/local/device.json` holds a random device id, made once *(convention)*. If the vault
  opens and `device.json` names another device, the state came from another machine: by a sync
  tool, a copy or a restore.
- Then the app treats `.allmend/local` as foreign:
  - It rebuilds what is derived (search index, PDF text, activity) instead of trusting it.
  - It moves the old folder aside as `.allmend/local.from-<device>-<date>`, which is hidden and
    kept, never deleted, so nothing is lost.
  - It shows one notice: "This vault's folder is being synced by <tool or 'another app'>.
    Allmend's per-computer files are being synced too," followed by the fix for that tool (§3.1)
    and a help link.
- **The lock:** a lock folder whose owner record names another device is treated as stale at once
  (10 seconds without change is the rule today). Another computer's writer can't be holding this
  folder's lock. The test is the device id, never a timestamp *(convention, the same reasoning as
  R-3.3.7)*.

### 3.3 Conflict copies become conflicts

- The patterns per tool are data, one entry each (tool, name pattern, how to find the original's
  name), not code branches *(convention, CLAUDE.md: "never hard-coded")*.
- vault-core lists conflict copies next to their original:
  - The index keeps them out of searches and lists. They are not notes, and their tasks are not
    counted twice.
  - Lint reports each one (`sync-conflict-copy`).
- The app shows a conflict card on the original, with the two versions side by side, what
  differs, and three choices:
  - **Merge:** our merge with no common base. Text both have is kept once, and the rest of each
    side is kept in a conflict callout. Nothing is dropped.
  - **Keep this.**
  - **Keep the copy.**
  
  The version not kept goes into history, so it can be undone. The copy file is removed only once
  the person has chosen. Until then the files stay exactly as the sync tool left them.
- **git markers:** a note with `<<<<<<<` / `=======` / `>>>>>>>` lines is shown with the same card,
  built from the two sides between the markers (§Q3).
- **MCP and the CLI** list conflict copies (`allmend lint`, an MCP lint result), so an agent sees
  them and leaves the choice to a person *(convention)*.

### 3.4 git: our merge driver

- `allmend merge-driver %O %A %B %P` merges a note three ways with vault-core's merge. A clean
  merge exits 0. When both sides changed the same lines, it writes our conflict callout (never
  git's markers) and exits 0, so `git pull` never stops on a note and nothing is dropped. §Q3 (b)
  is the alternative.
- `allmend init --git`, or a button in Settings → Vault when the vault is in a git repository,
  sets `.gitattributes` (`*.md merge=allmend`) and the driver in the repository's `.git/config`.
  It shows what it will write first.

### 3.5 Help page "Using Allmend with Dropbox, Syncthing, iCloud Drive, OneDrive or git"

- Per tool: how to set it up, what Allmend does for you, and what to avoid. For example, keep
  iCloud's "Optimise storage" off for the vault folder, if the spike shows placeholders break
  reading **(verify)**.
- Which tools are safest, and why (§Q1).

## 4. Options considered

- **Move all per-machine state out of the vault** (into the OS's per-user data folder, keyed by
  vault): this is the cleanest for sync tools. But the write lock must stay in the folder a sandbox
  shares (R-3.3.7), and a vault copied or moved would lose its history. It could be done for
  everything except the lock; that is §Q1 (b).
- **Tell people not to use sync tools:** they will anyway. It would also contradict "files you own".
- **Bring app sync forward:** the owner put it in 0.2.0 with the mobile apps (2026-12-03).

## 5. Tests and verification

- **The spike (step 1):** Syncthing in containers (two instances, real conflicts) and git, for
  real. Dropbox, iCloud Drive, OneDrive and Google Drive from their documentation and, where
  possible, a manual check by the owner on their machines (a short checklist).
- **Core:**
  - Conflict-copy patterns as data, with property tests: any name made by a pattern maps back to
    its original, and ordinary note names never match.
  - Device stamp: a foreign stamp gives a rebuild, the old state moved aside and kept, and the
    lock treated as stale.
  - The lock test that another device's owner record never blocks.
- **Merge driver:** git integration tests in a real repository (two clones, the same note changed
  in both, `git pull` gives our merge, no text lost); a property test that the driver never drops
  a line of either side.
- **e2e:** a vault with a Dropbox-style and a Syncthing-style conflict copy shows the card. Merge,
  Keep this and Keep the copy each do what they say and can be undone. A vault with a foreign
  `device.json` shows the notice.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Spike: Syncthing and git for real, the others from docs; settle the **(verify)** marks; findings in docs/spikes/ | 2 h |
| 2 | Core: device stamp, foreign-state handling, the lock rule, `.allmend/.gitignore`; spec and decision | 3 h |
| 3 | Core: conflict-copy table, index and lint, the base-less merge for a copy, git-marker reading | 3 h |
| 4 | `allmend merge-driver` and `init --git` / Settings setup, with git integration tests | 2 h |
| 5 | App: the notice, the conflict card for copies, Dropbox ignore and Syncthing line; 12 locales | 3 h |
| 6 | Help page, e2e, review loop | 1.5 h |

## Q. Questions for the user

1. **iCloud Drive and OneDrive, which can't exclude the per-machine folder.** (a) *(recommended)*
   Supported with the device stamp (§3.2): synced state is noticed, rebuilt and set aside, so
   nothing breaks, at the cost of some sync traffic; the help page recommends Syncthing or git for
   two computers. (b) Also move everything except the write lock out of the vault into the user's
   data folder (more work, about +0.5 day, and history no longer travels with a copied vault).
   (c) Not supported: the app warns and says so.
2. **Changing other tools' settings.** (a) *(recommended)* Set the Dropbox ignore attribute
   ourselves (it only affects `.allmend/local`, and we say so) but only show the Syncthing line,
   because `.stignore` is the person's file. (b) Show both, change nothing. (c) Change both.
3. **git conflicts.** (a) *(recommended)* Our merge driver writes our conflict callout, so `git
   pull` never stops on a note. (b) The driver leaves git's markers on a real conflict (git stops
   as usual), and the app shows them as a card.

## Q-a. Answers

- "this also goes to 0.1.0 - then after this, we do Android, iOS + iPadOS, and sync as the next big
  0.2.0 batch." (product owner, 2026-12-03)
- "your recommendation on all." (product owner, 2026-12-03), given on the open list: §Q1 (a),
  §Q2 (a) as narrowed by the build (Dropbox's attribute set by Allmend only on a `.allmend/local`
  it makes) and §Q3 (a), as built (decision
  2026-12-03-bring-your-own-sync-s-assumed-answers-q1-to-q3-are-confirmed); also review questions
  24–30 on this build (decision 2026-12-03-the-answers-to-review-questions-24-to-30-on-bring-your-own-s).

## Built

<!-- Conventions taken during the build, so they can be revisited. -->

Steps 1–6 built on 2026-12-03 (spec R-3.1.86, R-3.1.87, R-3.3.115 to R-3.3.120, R-3.4.31,
R-3.6.141 to R-3.6.144); §Q1–3 taken as recommended and marked assumed in the spec, then confirmed by the owner the same
day (§Q-a). The spike
(docs/spikes/2026-12-03-bring-your-own-sync.md) changed two parts of §3:

- **§3.2, moving `.allmend/local` aside: dropped.** A sync tool carries the move to the other
  computer, whose live folder is renamed under it, and the two then ping-pong (spike §5). Instead
  nothing is moved: the stamp is rewritten, another device's case-rename record kept under another
  name, its lock records broken at once, derived state checked by hash (R-3.3.116; decision
  2026-12-03-per-computer-state-from-another-device-is-noticed-and-left-i). Per-device folders or
  §Q1 (b) would also stop the history logs landing in a tool's conflict copies; left for the owner.
- **§3.1 / §Q2 (a), Dropbox: narrowed.** Dropbox deletes an ignored folder it had synced from its
  server and the other computers (spike §3), so Allmend sets the attribute by itself only on a
  `.allmend/local` it is making; an existing one at the person's word in the notice (decision
  2026-12-03-dropbox-s-ignore-attribute-is-set-by-itself-only-on-a-new-al).

Conventions:

- A device is the computer's user account: an id in the local data folder, made by the app, read
  by the CLI, so a sandbox without that folder has none and keeps R-3.3.7's lease (decision
  2026-12-03-the-device-is-the-computer-s-user-account-and-a-lock-record-).
- `.allmend/.gitignore` is `/local/` (anchored, spike §2), with two comment lines.
- Conflict-copy patterns are a small pattern language in `vault-core::sync_tools::COPY_PATTERNS`;
  iCloud Drive's and OneDrive's apply only in their folders, and every copy only beside its
  original. Google Drive has no pattern until one is seen (decision
  2026-12-03-sync-tools-and-their-conflict-copy-names-are-data-and-a-copy).
- The merge without a base takes the lines both have as the base, with a sentinel line where both
  have something else, so merge3's rules decide (R-3.4.31).
- The merge driver's callouts say `git: the other side`, never "this computer", because git runs
  it on rebases with the sides swapped; its line names the CLI by absolute path (R-3.3.119,
  R-3.3.120).
- `allmend init --git` on an existing vault only sets git up; `--dry-run` shows it.
- MCP gets a `lint` tool (the CLI's diagnostics), so agents see copies and markers (R-3.3.40).
- The notice's dismissals are per device, in `.allmend/local/sync-notice.json` (R-3.6.141).
- The help page is in English in the repository, as R-3.6.140's (R-3.6.144).

Step 12n, 2026-12-04 (product owner 2026-12-03: "as you recommend"): git already tracking
`.allmend/local` (which `.allmend/.gitignore` can't undo) is read from the index file, reported
by `lint` as the warning `git-tracks-local-state` and told once in the notice with the one-time fix
`git rm -r --cached .allmend/local`, never run by Allmend (R-3.3.122, R-3.6.153; decision
2026-12-04-whether-git-tracks-allmend-local-is-read-from-git-s-index-fi).
