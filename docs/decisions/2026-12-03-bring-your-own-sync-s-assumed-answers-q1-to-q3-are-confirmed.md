---
title: 'Bring-your-own-sync''s assumed answers Q1 to Q3 are confirmed'
date: 2026-12-03
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync, format]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.3", "3.6"]         # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Bring your own sync (docs/proposals/bring-your-own-sync.md, step 12c) was built on 2026-12-03 on
the recommended answers to its §Q1–§Q3, marked `(assumed 2026-12-03, not confirmed)` in the spec.
Shown the open list, the product owner answered: "your recommendation on all." (product owner,
2026-12-03).

## Decision

Confirmed as built, and the spec's assumption marks for exactly these answers removed:

- **§Q1 (a)** iCloud Drive and OneDrive, which can't exclude `.allmend/local`, are supported with
  the device stamp: synced state is noticed, kept and not merged; the help page and the notice
  recommend Syncthing or git for two computers. Marks removed in R-3.3.116 ("the per-computer
  state is kept, not merged") and R-3.6.141 (the notice's advice for iCloud Drive, OneDrive and
  Google Drive); also in decision 2026-12-03-per-computer-state-from-another-device-is-noticed-and-left-i.
- **§Q2 (a), as narrowed by the build** Allmend sets Dropbox's ignore attribute itself only on a
  `.allmend/local` it is making (an existing one at the person's word, since Dropbox then removes
  the folder from its server and the other computers; decision
  2026-12-03-dropbox-s-ignore-attribute-is-set-by-itself-only-on-a-new-al), and only shows the
  Syncthing `.stignore` line. Mark removed in R-3.3.118.
- **§Q3 (a)** `allmend merge-driver` writes a conflict callout, never git's markers, so `git pull`
  never stops on a note. Mark removed in R-3.3.119; also in decision
  2026-12-03-git-merges-notes-through-allmend-merge-driver-which-writes-o.

The proposal's §Q-a records the answer. The other `(assumed 2026-12-03, not confirmed)` marks of
this build (the CLI without a device, R-3.3.115; the sync tools' markers and paths, R-3.3.118;
Dropbox's and the other tools' copy patterns, R-3.1.86; lint and `--fix` on notes with git's
markers, R-3.1.56 and R-3.1.87; the quoted "Only in" label, R-3.6.142) are no §Q answer and stay
marked.

## Alternatives turned down

- §Q1 (b) moving everything but the write lock into the user's data folder (about half a day
  more, and history would no longer travel with a copied vault); §Q1 (c) not supporting iCloud
  Drive and OneDrive.
- §Q2 (b) change no tool's settings; §Q2 (c) also write Syncthing's `.stignore`, which is the
  person's file.
- §Q3 (b) leave git's markers on a real conflict and show them as a card (git would stop on
  notes).
