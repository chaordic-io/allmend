---
title: 'Whether git tracks .allmend/local is read from git''s index file, and linted as a warning'
date: 2026-12-04
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, format]         # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.54, R-3.3.117, R-3.3.122, R-3.6.141, R-3.6.153, R-3.6.144]
tests:
  - crates/vault-core/src/sync_tools/git_index.rs (versions 2 to 4, SHA-1 and SHA-256, stages counted once, extended flags, long names, split index and malformed or cut-short files; a property test over generated indexes and one over arbitrary bytes)
  - crates/vault-core/src/sync_tools/tests.rs (against real git: index versions 2, 3 and 4, a vault at the top and in sub-folders, a SHA-256 repository, a linked work tree's own index, a split index, no repository, no index yet; gone after the fix)
  - crates/vault-core/src/session/tests/sync_conflicts.rs (the notice once per device, the lint, never fixed for the person, told again after a fix and a re-track)
  - crates/vault-cli/tests/git_merge.rs (`allmend lint` in a real clone: reported, exit 5, gone after `git rm -r --cached`, nothing outside a repository)
  - app/src/shell/SyncConflicts.test.tsx (the notice's git step, title, Copy, help link, dismissal)
  - app/scripts/syncTools.test.ts (the help page's claims pinned to the code)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 12n (product owner, 2026-12-03: "as you recommend"): `.allmend/.gitignore` with `/local/`
(R-3.3.117) does not untrack what git already tracks, so a vault whose `.allmend/local/` was
committed earlier keeps sending this computer's state to the other clones. The app is to say so
once with the one-time fix, and `allmend lint` / MCP's `lint` are to report it, with the
detection done without shelling out if feasible.

## Decision

- **Detection reads the index file** of the work tree the vault is in
  (`vault-core::sync_tools::git_index::count_under`, `git::tracked_local_files`): the entries'
  paths of versions 2, 3 (extended flags) and 4 (prefix-compressed names), with SHA-1 or SHA-256
  object ids as the common config's `extensions.objectFormat` says; a linked work tree's own
  index; the vault's path inside the work tree as the prefix. No git program is run, so it costs
  no process on every open and `lint`, needs no timeout, and works where git isn't installed
  (a clone synced from elsewhere). An index it cannot read (a split index, `core.splitIndex`,
  whose entries live mostly in a shared file; an unknown version; a damaged file) counts as
  tracking nothing and is logged at debug level only: saying nothing is the conservative outcome
  for a notice, and none of these is a failure of ours (E9).
- **Lint code `git-tracks-local-state`, a warning**, on the path `.allmend/local`. Warnings in
  R-3.1.54 are what "probably needs attention" and a person's action, as `sync-conflict-copy`,
  `git-conflict-markers` and `members-file-on-server` (leftovers that need removing) are; info is
  kept for forms `fix` would rewrite and for things that need no action (`unused-attachment`,
  `possible-sync-conflict-copy`). Tracked per-computer state does need action: every commit carries
  the lock records, history logs and the device stamp to other clones, which is exactly what
  bring-your-own sync set out to stop (R-3.3.116, R-3.3.117). So `lint` exits 5 until it is fixed.
  `lint --fix` does not fix it: the fix changes the person's repository, not the vault.
- **The fix is given for the vault's folder**: `git rm -r --cached .allmend/local`
  (`git::UNTRACK_LOCAL`), the same text in every vault, in the notice (with Copy), in the lint
  message and on the help page. git takes pathspecs relative to the current folder, so it works
  whether the vault is the repository's top folder or a sub-folder, and needs no quoting of a path
  with spaces. Nothing in Allmend runs it.
- **The notice** is the existing sync-tool notice (R-3.6.141) with a `git_untrack` field; git is
  named in its title with the other tools only then. It is shown once per device; a dismissal
  records whether git tracked the files at that moment, so after a fix and a later re-track it is
  told again.

## Alternatives turned down

- **Running `git ls-files .allmend/local` with a timeout:** a process per open and per `lint`,
  a dependency on git being installed and on `PATH` (the app started from a desktop launcher may
  not have the shell's `PATH`), and the error handling of a child process (a hung or missing
  git, a git refusing the repository as "dubious ownership"), for a question a ~150-line reader of
  a documented format answers. Nothing in vault-core shells out today; this would have been the
  first.
- **A crate for the index (`gix-index`):** a large dependency tree (gitoxide) for reading paths
  from one file (E6).
- **Reading the shared index of a split index** (and applying the link extension's EWAH
  bitmaps of removed and replaced entries): rare setting, more format to get right; answered as
  "can't tell" instead. Revisit if someone with `core.splitIndex` asks.
- **Severity info:** would leave `lint` clean and agents silent while each commit spreads the
  state; turned down for the reason above.
- **The fix written from the repository's top folder** (`git rm -r --cached <vault>/.allmend/local`):
  a path to quote per shell and platform, and the person opens the terminal in the vault more
  often than at the repository's top in the case where they differ.

## Conventions taken during the build

- The count says how many files (`git tracks 19 files of this computer's own state …`); paths in
  conflict (several merge stages) count once.
- A vault folder name that isn't UTF-8 counts as tracking nothing (git's paths are bytes; rare).
- Paths are compared byte for byte, as git stores them: a vault opened through a path whose case
  differs from the repository's on a case-insensitive file system is not matched.
