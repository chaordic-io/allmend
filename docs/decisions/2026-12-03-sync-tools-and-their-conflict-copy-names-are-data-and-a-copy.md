---
title: 'Sync tools and their conflict-copy names are data, and a copy counts only beside its original'
date: 2026-12-03
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, format]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.3.1"]                     # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync_tools/tests.rs, crates/vault-core/src/session/tests/sync_conflicts.rs]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/bring-your-own-sync.md §3.3: "The patterns per tool are data, one entry each …
not code branches (CLAUDE.md: "never hard-coded")". The spike (§4) confirmed Syncthing's pattern
by running it; Dropbox's, iCloud Drive's and OneDrive's come from help pages only, and Google
Drive's documentation gives none. iCloud's `Note 2.md` and OneDrive's `Note-PC.md` look like
ordinary names (spike §5).

## Decision

- `vault-core::sync_tools::TOOLS` (how each tool's folder is recognised: marker names, path
  segments, environment variables, whether it can exclude a folder, its display name) and
  `COPY_PATTERNS` (each copy name in a small pattern language: `{stem}`, `{ext}`, `{any}`,
  `{date}`, `{ymd}`, `{hms}`, `{id7}`, `{n}`, `{host}`). A new tool or variant is a row.
- A pattern is *sure* (Dropbox's "conflicted copy", Syncthing's `.sync-conflict-`) or applies only
  when the vault is in that tool's folder (iCloud Drive, OneDrive). Google Drive has no pattern
  until one is seen.
- A name is a copy only when the original it names exists beside it (R-3.1.86), so the only
  version of something is never hidden. A copy of a note is out of the index, lists and search;
  lint reports it (`sync-conflict-copy`); the card resolves it.
- git's markers are read into the same two versions (R-3.1.87); a copy and a marked note are
  merged without a base by a longest-common-subsequence base with a sentinel line per clash
  (R-3.4.31), so merge3's rules decide and nothing is dropped.

## Alternatives turned down

- **A regular-expression crate:** a new dependency for a dozen fixed forms; the pattern language
  is ~150 lines with property tests that every rendered name maps back.
- **iCloud's and OneDrive's patterns everywhere:** they would hide real notes (`Chapter 2.md`).
- **A Google Drive guess (`Note (1).md`):** not in its documentation; the owner's hand check
  (spike §6) decides.
- **merge3 with an empty base for a copy:** every differing stretch would be "both inserted" and
  kept as plain text without a callout, so the person would not see the clash.

## Amendments

- 2026-12-03, review question 25 (answered by the product owner's standing instruction, more
  conservative than the reviewer's recommendation; marked assumed): a OneDrive name
  `<stem>-<host><ext>` is a copy, hidden from the index, lists and search and offered on the
  card, only when `<host>` is the name of a computer known to share the vault (any case): this
  computer's host name, or one in the names the vault's device stamp records (OneDrive syncs
  `.allmend/local`, so the other computers' names arrive with it). Any other match stays a note;
  lint reports it as `possible-sync-conflict-copy` (info, so it does not count as a problem) and
  the card does not offer it, so a real note is never removed by mistake. Turned down: the
  NetBIOS upper-case shape as a fallback (still hides real notes named in capitals), and the
  current "any suffix" rule. A property test pins that an ordinary kebab-case or date suffix is
  never hidden unless it is a known computer's name (`crates/vault-core/src/sync_tools/tests.rs`).
  R-3.1.86.
- 2026-12-03, review question 30 (the same instruction): an id inside a diff3 base section never
  counts toward `duplicate-id`, since the base is no version a person keeps; R-3.1.87 now says
  so.
- Questions 25 and 30 confirmed by the product owner on 2026-12-03 (decision
  2026-12-03-the-answers-to-review-questions-24-to-30-on-bring-your-own-s); R-3.1.86's and
  R-3.1.87's marks for them removed.
