---
title: 'A vault moves between servers as a JSON Lines history archive; lost versions fold into opening revisions; an archive never names this server''s other people'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server, sync/app]     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.23, R-3.8.24, R-3.6.175] # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/vault_move.rs, crates/allmend-server/src/moving/tests.rs, app/src/shell/settings/ServerPanel.test.tsx, app/src/core/webServer.test.ts, app/src/platform/webAccounts.test.ts] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/12            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/12 (docs/proposals/app-sync.md step 13, §3.16): "the operator's 'Server' page; vault
move SaaS ↔ self-hosted with history (export, Upload), in the smoke run". The owner took the
recommended answers of §Q20 (a "Server" page for the operator, plus the CLI) and §Q21 (moving both
ways with history, from the app, tested in the smoke run) on 2026-12-01. The proposal left "the
history archive's import" to verify in the build: no import existed, and `allmend-server export`,
promised in docs/spec/05-server.md "Backups", was not built either. The technical choices below
were made by the agent while building them.

## Decision

- **One archive, made and read by the server** (crates/allmend-server/src/moving.rs): JSON Lines
  (`application/x-ndjson`), a `header` line (`format` 1, `name`, `head`, `exported_at`, `source`),
  a `blob` line per content the store still holds (base64), then a `change` line per revision 1
  to `head`, each the store's log object as it is. `GET /vaults/{id}/export` streams it;
  `POST /vaults/import` streams it in, line by line, each line at most one file's size
  (`[sync] max_blob_bytes`), so neither side holds more than one content at once. The command
  line's `allmend-server export <vault> <dir>` writes the same archive as `history.jsonl` beside
  the files as they are now (`vault/`), and `allmend-server import <archive> --owner <email>`
  takes it; both share the HTTP code.
- **An import is a new vault, made as a creation is** (R-3.9.1): in the store first, blobs as they
  come, changes kept, then checked as pushes would be (each applies to the files before it, each
  path it creates follows R-3.9.5), committed, snapshots at R-3.9.6's revisions, and the account
  record last. Any refusal removes the store vault again; the vault quota (R-3.8.21) is checked
  before the store is touched and again under the account's lock.
- **Versions GC removed at the source fold** (`moving::plan`): GC (R-3.9.9) deletes blobs whose
  changes are past retention, so an older vault's log names contents its archive can't hold, and
  the store refuses a change whose blob is missing. The history up to the last revision whose
  versions are gone, and on to the first revision whose files are all present, becomes opening
  revisions by the importer, at that revision's time, putting those files (1,000 puts each, a
  push's limit); the changes after it are replayed as they were. An archive that lacks a file's
  current content is refused (`archive_incomplete`, naming the files): the move would lose it.
  A property test checks that any plan ends at the source's files and replays the tail unchanged.
- **An archive never names another person or device of this server**: a change keeps its actor,
  device, time and client change id, but a `user:` or `device:` id that is an account or device
  token of the importing server, and not the importer's own, is recorded as `moved-<id>`. The
  importer's own ids stay theirs, so a vault moved away and back keeps its owner's changes as
  theirs; ids the server doesn't know stay as they were; agents' names stay (a device may vouch for
  any agent's name, R-3.9.14, so a name claims no account).
- **The operator is the first account** (`GET /me`'s `operator`, `GET /server/accounts`, the
  operator's only, 404 for anyone else), since R-3.8.2's first account is the one that set the
  server up; no role is stored.
- **The Server page lives under a server's row in Settings → Accounts**, as optional
  `AccountsApi.serverPage?`, `exportVault?` and `importVault?`, filled by the web platform only (as
  `info?` and `acceptInvite?` are): the desktop's calls run in its shell, outside this task.

## Alternatives turned down

- Moving with the client's Upload and pushes: a push is recorded as its pusher now, so the
  history's actors and times would be lost, and versions only the server held would not move.
- Copying the store's objects (`log/`, `blobs/`, `snapshots/`) to the new bucket: needs access to
  both buckets, which a SaaS user never has, and keeps foreign ids as they were.
- A zip or tar archive: a dependency on both sides (the web app included) for what one text
  format with base64 already does, and not streamable line by line.
- Refusing an archive with any missing version: every vault older than the retention window
  (30 days) with an edited file could never move.
- Keeping every imported actor as it was: an archive is the importer's claim, and could name a
  person of this server as the author of words they never wrote.
- Recording every imported change as the importer: loses who did what, which the move is for.
- An operator role in the account database or `[operator]` config: something to set and to keep
  consistent, for the one account that exists first on every server anyway.

## Conventions taken during the build

- The archive file is named `<vault name>.allmend-history.jsonl` (characters file systems refuse
  replaced by `-`).
- Export is any member's who can read the vault (it holds nothing a pull doesn't); agent tokens
  get `user_token_required` for both export and import.
- New problem codes: `invalid_archive` (422, with `line` when it is about one) and
  `archive_incomplete` (422, with `paths`).
