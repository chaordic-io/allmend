# 04 — Sync

## Goals

- Full offline use on every client, with any amount of divergence.
- Multiple users and agents writing to the same vault.
- Works when files are edited by tools that know nothing about the app (`sed`, editors, agents).
- Never silently lose an edit. Keep history.

## Why not a CRDT as the source of truth

A CRDT (Yjs, Automerge, Loro) only works if every edit goes through it. Agents and
editors that write files directly bypass it, after which the CRDT state and the file
disagree. We treat files as the truth and merge text, as git does, but with merging
that understands tasks. Live co-editing sessions can be added later as an overlay
(see the end of this doc).

## Model

- Each vault has a **head revision** `R` (a monotonic integer), a **manifest** at each revision
  (`path → blob hash`), and an append-only **change log**. All of them live in the vault store, which
  is object storage and authoritative (05-server.md "Vault store layout"). `allmend-server` is the only writer
  in phase 2, and direct client-to-store sync comes later on the same layout.
- A **blob** is file content addressed by SHA-256. Blobs are immutable.
- A **change** is `{rev, actor, device, timestamp, ops: [put(path, hash, base_hash) | delete(path, base_hash) | rename(from, to, base_hash)]}`.
- Each client stores, for every file, the **base**: the blob hash it last synced, plus a
  local copy of that content (needed for 3-way merge).

## Protocol

1. **Detect local changes:** compare working files with their bases (the file watcher,
   plus a full scan on start).
2. **Pull:** `GET /vaults/:id/changes?since=<rev>` returns changes and missing blobs.
   For each remote change to a file:
   - Not changed locally: write the remote content and update the base.
   - Changed locally: **3-way merge** (base, local, remote), write the result, and set
     the base to the remote version. The merged result is now a local change.
3. **Push:** upload missing blobs (`PUT /blobs/:hash`, idempotent), then
   `POST /vaults/:id/changes` with ops that each carry their `base_hash`.
   - Each push is one actor's: a local agent's own work goes as `agent:<name>`, which the device
     vouches for and the server records with the device; the rest as the device's person
     (SPEC R-3.4.27, R-3.9.14). An agent given its own sign-in on this computer pushes its work
     with its own agent token instead, recorded with no device; that token refused, the agent's
     push is refused, never sent with the device's token; only that agent's changes wait, the rest
     of the round is pushed, and the round then fails with the refusal; what it did for the rest
     (its files left out among it) stays readable from `SyncClient::held_report`. A file that
     another device also changed meanwhile is merged and goes out as this device's, with the held
     agent named as a co-author (SPEC R-3.4.36, R-3.9.14): the pull notes the agent whose own
     work alone the merge took in (`SyncState::merged_agents`, saved with the merge), the merge's
     own history record on this device names it as its co-author, the push of that file names it
     in `coauthors`, and the note is dropped once the push commits. The note follows the file's
     renames that history recorded, so a merged file renamed before its push keeps the credit.
   - The server checks each op against the head manifest: an op is accepted only if its
     `base_hash` matches the head content for that path (**per-file CAS**).
   - If every op is accepted, the server commits a new rev by creating its log object in the
     vault store (05). If another replica took that rev first, the server re-checks against the new
     head and retries, so the client sees no difference. If any op is rejected, the
     whole change is rejected with the conflicting paths. The client pulls those paths,
     merges, and retries.
   - Per-file CAS means two writers only contend when they touch the same file.
   - A path the server would refuse (a letter-case twin, a file where another file needs a
     folder) and a file whose content is larger than the server takes stay on that device only,
     reported as skipped; everything else still syncs (R-3.4.22).
   - Clients ignore op fields they do not know when they read changes, so a newer server does not
     stop older clients; the server refuses unknown fields in a push (R-3.4.20).
4. **Notify:** clients keep a WebSocket or SSE connection open for `rev` announcements
   and pull on each. Local edits are pushed after a short debounce (~1s). A stream silent
   for twice the server's keep-alive interval is reopened, and a round runs at least every
   5 minutes and when the app gains the focus or the computer wakes, in case a stream stalled
   unnoticed (R-3.4.26). Of the clients on one folder (the app, the CLI, a local MCP agent),
   only one syncs at a time, through a lock file (R-3.4.21).
5. **Connect:** a folder meets a server vault once, by Upload, Open from server or a link; each is
   one first sync that matches equal files by hash and is refused, writing nothing, when any file
   differs on both sides (R-3.4.34). Every round is one trace, sent as `traceparent` (R-3.4.28).

Remote MCP writes run on the server as a client with no local divergence: read the
head, apply the edit, push with CAS, and retry on conflict.

## Merge algorithm (in the core, shared by all clients)

1. Parse base, local and remote into **blocks**: frontmatter, headings, paragraphs,
   list items, and task items with their indented subtree.
2. **Match tasks by `@id`** across the three versions. A task without an id is matched
   by text similarity within the same position region.
3. **Merge each matched task by field:** title, status and each token separately. If one
   side changed a field, take it. If both changed it to different values, apply:
   - status: completion wins over reopen, and the later `@done` wins;
   - dates and priority: the change with the later timestamp wins, and the losing value
     is recorded in history;
   - title: 3-way merge the text, and fall back to a conflict block.
4. **Move and delete:** if a task was deleted on one side and edited on the other, keep
   the edited version. Moves within a file follow the side that moved it.
5. **Everything that is not a task:** line-based diff3.
6. **Frontmatter:** merge by key.
7. **Recurrence dedup:** if two open tasks carry the same `@prev(id)`, keep the one with
   the lowest id and drop the other.
8. **Unresolvable hunks** become a conflict callout, and nothing is lost:

```markdown
> [!conflict] Remote version — Sam's phone, 2026-11-25 14:02
> Original paragraph as Sam wrote it…
```

A conflict inside a pipe table puts its callout after the table's last line, so the table still
reads as one (SPEC R-3.4.13, confirmed 2026-12-08).

The UI shows conflict callouts with "keep mine", "keep theirs" and "keep both". `vault
lint` lists them. The merge's history record keeps each callout's local text (SPEC R-3.4.24), so
"keep theirs" knows what to replace without a marker in the file; once that text has changed, only
"keep mine" and "keep both" are offered (SPEC R-3.6.24).

## Claims

A claim (SPEC R-3.3.79) is a conditional write: in one folder the core's compare-and-swap
under the write lock makes exactly one of several claims win. Across devices it would not: two
devices could each claim a task offline, and the merge would keep both (`@status` takes one
side, `@assign` is a set, R-3.4.6, R-3.4.7). So with a sync server a claim succeeds only once
the server has committed it (SPEC R-3.4.30): the client pulls, claims locally, pushes that one
file at once; a push the server refuses as out of date puts the claim back, pulls and decides
again on the server's version; offline, a claim is refused ("can't claim while offline").
The server settles claims by the file, so with a server a claim that would change nothing in it (a vault without statuses, and the claimant already assigned or a person without a handle) is refused before it writes (`unconfirmable`), and a claim or other write with nothing to push never counts as committed; a release with nothing to push ends the claim locally (its release note kept), as the claim it ends never reached the server either (SPEC R-3.4.30; confirmed 2026-12-08; review question Q12, docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md).
A known limit (review question Q11, docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md): a claim that changes nothing in the file is confirmed only in its own folder. With a server it is refused, so the limit is such a claim made without one (before a server was set): the server and other devices never see it, and another device's claim that changes the file wins there too (SPEC R-3.4.30; the refusal kept over the limit, confirmed 2026-12-25).
Without
a server there is nothing to merge: claims are reliable in the one folder. A folder that
another tool syncs between devices (a file-sync service) is outside this, as every write is
(R-3.3.7). The desktop app has no sync yet: its "Take this" is a local claim until app sync
comes.

## Renames and deletes

- Renames are explicit ops when the app or CLI does them. When an external `mv` is
  seen, the client infers a rename from an identical blob hash or the same note `id`.
- A delete that conflicts with a remote edit is turned into "keep the edited file".

## Attachments and binaries

Whole-file: last writer wins, and the losing version is kept in history and surfaced
as `name (conflict 2026-11-25).ext`.

## History and undo

- The server keeps every change and blob, subject to retention: everything for 30 days,
  then daily snapshots. Configurable for self-hosting.
- **Undo a change** = compute the inverse ops against the current head, using the same
  merge machinery, and push it as a new change by the undoing actor. This is what the
  agent change feed uses.
- Local-only vaults keep a lighter local history in `.allmend/local/`. Each device compacts its
  own history when a vault opens, at most once a day, and keeps any line it cannot read (one a
  newer version wrote) as it is (R-3.3.12). A merge's losing values and dropped recurrence
  duplicates are in the merge's history record (R-3.4.24).

## Local-only mode

A vault with no server configured never syncs. Everything else works, including CLI
and stdio MCP. A local vault can later be attached to a server with `allmend remote add`.

## Clients' local storage

| Platform | Files | Sync state and index |
|----------|-------|----------------------|
| Desktop | a real folder the user picks, which agents can work on directly | `.allmend/local/` (SQLite) |
| iOS | the app's Documents folder, visible and editable in the Files app | SQLite in the app data directory |
| Android | a folder the user picks (Storage Access Framework) | SQLite in the app data directory |
| Web | a folder the user picks (File System Access API, Chromium-based browsers), else OPFS | SQLite (WASM) on OPFS |

On every platform the working copy is plain markdown on local disk where the platform allows it
(docs/decisions/2026-11-25-clients-keep-vaults-as-real-folders-on-local-disk.md).

## Live co-editing

Built in app-sync step 14 (docs/proposals/app-sync.md §3.15; SPEC R-3.6.176 to R-3.6.178,
R-3.9.15 to R-3.9.18; the desktop app since app-sync task 23). When two people have the same
note open in the web or desktop app, it starts a short-lived CRDT session (Yjs) for
character-level real-time editing and cursors. It writes the
resulting markdown through the normal sync path. The CRDT state is temporary and never the truth.

- **Presence** rides the vault's event stream, opt in (`?live=<participant>`), and is said with
  `POST /vaults/{id}/presence` every 15 s; the server keeps it in memory only.
- **On the desktop** the shell (app/src-tauri/src/live.rs) opens the live stream, and sends the
  presence and the relay, with the device's sign-in and certificate rules (R-3.4.32, R-3.4.33):
  the page asks for them by participant (`live_open`, `live_presence`, `live_relay`,
  `live_close`) and hears the stream's `presence`, `relay` and `resync` as `shell://live`
  events, and `closed` when the stream ended; which vaults have a stream (`live_targets`) is
  asked again whenever a vault's sync changes and whenever a stream ends or can't be opened. Each
  stream `live_open` opens is numbered, and its events and `live_close` name that number, so a
  late close or end of a participant's older stream never touches its newer one; of two opens of
  one participant the one asked last stays. Closing a vault closes its streams. A stream the page
  closes stops being read at once and is closed on the server by its next keep-alive (15 s).
- **The relay** (`POST /vaults/{id}/relay`) passes opaque messages to the note's other editors:
  the Yjs sync steps and updates, cursors as Yjs relative positions, and the writer's word of
  what its last write held (the file's hash and the session's state vector). A writer that
  starts (or starts again) says first that its session document is new; the others, whose
  documents came from an earlier one, end their session and join afresh, so no editor merges two
  documents' seeds and shows the text twice.
- **The writer** (who opened the note first) writes the session's text through the normal save;
  the others write nothing until the session ends, when one whose typing the writer's last write
  didn't hold saves it as a normal change.
- **The bridge:** a change from outside the session (sync bringing another device's or an
  agent's change into the writer's file) is mapped through what the session changed since the
  writer's last write (`outside.map(since)`; `since` becomes `since.map(outside)`) and applied
  into the Yjs document, so the next write keeps it; where both inserted at one place, the
  file's insertion goes first, so its whole lines never run on after what was typed. Its property test: any outside change on any
  line, while both type, is in the file after the next write, and no typed character is lost
  (app/src/shell/editor/liveText.test.ts, liveSession.test.ts).
- **Attribution:** each write of a session names the session (an id in its Yjs document, so a
  writer who takes over keeps it) and everyone else whose typing reached the writing page
  (`coauthors`, `user:<id>`), in its history record and its push; the server takes only members
  of the vault, and every device's Changes feed shows the session as one group, undone as a whole
  (SPEC R-3.6.177, R-3.9.14).
- **Ending:** one participant left, a lost live stream or relay, sharing turned off or the note
  closed; offline nobody is ever in a session, and a session never blocks editing. A `resync` on
  the live stream (relays may have been lost) ends the session and starts it again (R-3.9.16). The writer that closes the note tells the others what its
  last write holds before its presence ends, and text a closing editor can't write is kept for
  when the note opens again.
