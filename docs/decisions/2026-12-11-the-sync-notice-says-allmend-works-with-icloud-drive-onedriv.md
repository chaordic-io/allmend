---
title: The sync notice says Allmend works with iCloud Drive, OneDrive and Google Drive
date: 2026-12-11
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.141, R-3.6.144]  # the docs/SPEC.md section(s)
tests: [app/src/shell/SyncConflicts.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
from:
---

## Trigger

Product owner, 2026-12-11: "The warning about iCloud when creating a vault on it is a bit too
strongly worded, we don't want to dissuade people from using iCloud, how could we reword it?" The
notice said: "iCloud Drive can't be told to skip a folder, so Allmend's own files for each computer
are synced too. Allmend notices and copes. For two computers, Syncthing or git is the safer
choice." The agent proposed wording; the owner: "Use the recommended wording. Also adjust
appropriately for other sync services that might have this sort of wording."

## Decision

- The notice for a tool that can't skip a folder (iCloud Drive, OneDrive, Google Drive;
  `syncNotice.cannotExclude`) says that Allmend works with it, that it also syncs a small folder of
  Allmend's own files for each computer, that Allmend recognises the other computer's and handles
  them so notes and tasks are never affected, and that with two computers History may show only one
  computer's changes. It no longer calls Syncthing or git "the safer choice" (which replaces that
  part of §Q1 (a), decision 2026-12-03-bring-your-own-sync-s-assumed-answers-q1-to-q3-are-confirmed;
  the rest stands). "History" is the app's name for the change history.
- The same tone for the other texts of the notice: the title says the vault "syncs with" the tool
  (was "is in a folder synced by"), or "with another app"; the text for another computer's files
  found (`syncNotice.foreign`) says this is expected and Allmend handles it (was "Allmend noticed and
  carries on"). The Dropbox, Syncthing and git texts were already neutral and say what to do.
- Every claim stays: what is synced, that notes are unaffected, the History limitation. Written
  anew for each of the 12 locales, in their established informal register and terms.
- The help page (docs/help/using-allmend-with-sync-tools.md) says the same: Allmend works with each
  tool; Syncthing or git are offered for keeping the full change history on every computer, not as
  the safe choice.

## Alternatives turned down

- No notice for these tools at all: people would not learn why History can show one computer's
  changes, and the notice is also where another computer's state is reported (R-3.3.116).
- Keeping the recommendation in the notice with softer words: it still reads as "don't use iCloud";
  it lives on the linked help page instead.
