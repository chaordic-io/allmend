---
title: Assumptions taken while building phases 1 and 2
status: accepted
date: 2026-11-25
area: [format, sync, server, ux]
decisions: [2026-11-27-the-build-assumptions-of-phases-1-and-2-are-confirmed-as-bui]
---

> Each point below is marked as assumed and not confirmed where it appears in the spec. The
> option the build took, which is the recommended one, is the one stated first. Answers become
> decisions in `docs/decisions/` and the markers are removed.

## Request (verbatim)

"do phase 1 and phase 2 in full now. Follow the discipline workflow and approach." (product owner,
2026-11-25)

## Summary

While building, the agents met behaviour the spec and decisions didn't settle. Each one took the
most conservative reading and marked it. They are batched here so they can be answered together.

## Q. Questions for the user

Each is marked as assumed and not confirmed in the spec. The recommended option is first.

Store (SPEC 3.5):
- A change's `parent` is always `rev − 1`.
- `device` may be null.
- A vault id is 1–64 characters of `A-Z a-z 0-9 _ -`.
- `path_style` defaults to true.
- The store's actor kinds are only user, device and agent; the server maps `external` and `system` onto the pushing device.

Merge (SPEC 3.4):
- Cancelling counts as completing and beats a reopen; done against cancelled goes to the later edit.
- "Later edit wins" also applies to `@every`, `@est`, `@project`, `@prev`, `@id` and indentation.
- `@remind`, `@assign` and unknown tokens are merged as sets (both sides' additions and removals combine).
- A title clash puts the callout directly under the task line, indented.
- Plain text deleted on one side and edited on the other keeps the edit, with no callout.
- Two insertions at the same place keep both, with no callout, in a fixed order.
- A task moved to different places by each side is kept at both.
- Recurrence dedup only applies to open tasks with an id added by each side (narrower than 04).
- A binary conflict copy is dated by the losing edit's date.

Sync API (SPEC 3.9):
- Two users' agents can both appear as `agent:claude`, because names are unique per creator only (or: add the creator to the actor name).

Accounts (SPEC 2, 3.8):
- Sign-up closes after the first user unless the operator sets `mode = "open"`.
- Only owners see members' emails.
- An agent token never has more power than its creator's current role, and none once the creator is removed.
- An owner of any vault in a token's scope can revoke the whole token.
- Invites are for editor or viewer only, last 7 days by default (1–30), and return a token with no email sent; the accepted address is not verified.
- Passwords are 12 characters to 1024 bytes.
- Device tokens never expire (or: an idle expiry).
- Deleting a vault is a soft delete; when its data is purged is open.
- A non-owner can't leave a vault on their own (SPEC 2 table).

App and licences (SPEC 3.6):
- The app opens on Today.
- The global hotkey is Cmd/Ctrl+Shift+Space. Under Wayland the hotkey isn't registered and the CLI fallback applies.
- The UI follows the system language, with no in-app setting.
- Capture goes to the first open vault.
- "Vault" stays untranslated as a product term in every locale.
- The completion toast lasts 6 s; the editor saves 800 ms after typing stops; the Changes feed groups entries less than 15 minutes apart; Ctrl/Cmd-click opens a link.
- MPL-2.0 dependencies are allowed. Tauri requires them, and they are file-level copyleft, compatible with proprietary distribution (deny.toml).

Quick capture (SPEC 3.7, marked):
- "tonight" means 19:00 (recommended), or today with no time.
- A reminder that names only a day fires at 09:00 (recommended; it is a context field, so it can become a setting).
- A weekday said on that same day means next week's (recommended), or today.
- "every …" with no date sets no `@due` (recommended), or due gets the rule's first occurrence.
- `@name` is always an assignee, except format keys (recommended), or only names from a known list of handles.

Format (SPEC 3.1, marked; the agent's reading first):
- Ids: any `0-9a-z`, 4–8 chars, accepted on read; new ids are 6 chars of lowercase Crockford base32.
- Tasks inside block quotes (`> - [ ]`) and `- - [ ]` items are not tasks.
- Token keys are case-sensitive (`@Due` is unknown).
- A token needs whitespace before it and whitespace or end of line after it (`@due(x).` is title text).
- Dates: `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM`, `±HH:MM` offsets only; no seconds, no `Z`.
- `@est` is `Nh`, `Nm` or `NhMm` only (`1d` invalid).
- Tags need a letter (`#2026` is not a tag) and whitespace or line start before `#`.
- Wiki links: `|` is not an alias separator.
- Non-task bullets nested under a task are its description.
- Frontmatter `tags` as one string is split on commas and whitespace.
- Paths: also no control characters; at most 255 bytes per segment.
- Lines added to a CRLF file use LF.

Recurrence, projects, ops, lint (SPEC 3.1, R-3.1.32–56):
- `weekday` means Monday–Friday (weekends differ by country, so it may need a vault setting later).
- Rule words are case-insensitive; three-letter weekday names are accepted.
- A month step counts from the clamped date (31 Jan → 28 Feb → 28 Mar); `month on 31` keeps month ends.
- `@start` and `@remind` shift with `@due`; only the task line repeats, and subtasks and description stay with the done task.
- Cancelling a recurring task makes no next instance.
- An instance generated for a ticked task without `@done` gets `@done(today)`.
- Project keys are case-sensitive. A root `index.md` is a single-file project. A later duplicate key falls back to a generated one.
- A subtask's own `@project` beats its parent's.
- A missing section heading is added as `## name` at the end of the note.
- Triage of an inbox subtask adds a token. Moving into a project removes the `@project` token.
- Promote to note: the title drops tags and brackets, the note goes in the task's folder, and ` 2`, ` 3`… are added on clashes.
- ~~Link resolution ignores case.~~ Answered 2026-11-27: one resolver, paths, names and titles ignoring case (decision 2026-11-27-one-link-resolver-matching-paths-ignoring-case). A note rename doesn't touch links by title, and reports reference-style links instead of rewriting them.
- Recurrence dedup ranks tasks without an id last, and keeps (with a warning) a duplicate that has subtasks or a description.
- "Lint-clean" means no errors or warnings; `non-canonical-task` is info only.
- `lint --fix` canonicalises every task line.
- Also, from 01 as written: an overdue recurring task keeps its schedule, so the next date can still be in the past; and every task an op touches gets an `@id`.

Vault folders and history (SPEC 3.3.1):
- ~~Symlinks are skipped, never followed.~~ Answered 2026-11-27: never followed, and reads and writes through one are refused (decision 2026-11-27-paths-through-a-symlink-are-refused).
- ~~Upcoming = `due:next7d is:open`, sorted by due then priority, grouped by due.~~ Answered 2026-11-26: every dated open task, overdue first and marked (decision 2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view).
- Missing config defaults: name `Vault`, timezone `UTC`.
- Outside writers (accepted limits): on Windows, or a file system without atomic exchange, another program's save in the tiny window between check and rename can be replaced. A program writing in place at the same instant can lose that write everywhere. History still records both.
- Compaction groups older changes by UTC day.
- The watcher ignores hidden names, `.git/`, swap and temp files, `~` names and `.mimirbase/local/`.

Index (SPEC 3.2.1):
- `@project(key)` with an unknown key puts the task in no project (the Inbox); or it falls back to the task's location.
- `group: due` groups by day, not by buckets.
- The agenda shows open tasks only.

Queries (SPEC 3.2, marked; recommended option first):
- Unknown `key:` is an error and the text must be quoted, or it is treated as text.
- Due compares by date only, so 09:00 is not overdue at 10:00; or it compares the clock time.
- Date forms: `yesterday` added; nextNd/lastNd/this-week on every date field; `overdue` on due only; no `w`, no `next-week`.
- A task without a priority matches no `p:`; `-has:p` finds them.
- Names compare case-insensitively; paths compare exactly.
- `in:` matches whole path segments, or a raw prefix.
- `note:` matches the title only.
- `field:` durations in h/m only, integers only, `=` only for text.
- Sort keys due/start/done/p/title/path/project with no descending; group by project/due/none.

Earlier:

1. The server's vault store is S3-compatible only, with local disk for clients only (docs/spec/05-server.md
   "Storage"; question in docs/proposals/sync-server.md §Q1). Options: S3 only (assumed, recommended) or also local disk.

MCP and CLI (SPEC 3.3.2–3.3.3):
- The MCP actor is the client's name (in phase 2, the agent token's name).
- `write_note` on an existing note needs `expected_rev`; without one it fails as a rev mismatch.
- The prompts' wording and their `focus` argument.
- CLI output is English only.
- `mimirbase project new` makes a folder project (`projects/<title>/index.md`), or one note with `--single`.
- The agenda groups by due date only.

Sync client (SPEC 3.4.1):
- One sync client per vault folder at a time.
- Files other than notes (`.mimirbase/config.toml` included) sync whole: last writer wins, the loser kept as a conflict copy.
- Hidden names outside `.mimirbase/` are not synced (same set as the watcher).
- A fresh clone writes `.mimirbase/config.toml` before opening; if it differs from the server's, a conflict copy results.
- When a remote rename's target already exists locally, the remote file comes back as a separate file (its text kept twice, not lost).

CLI sync commands (SPEC 3.3, R-3.3.61–66):
- Before a vault exists (`login` before `clone`), credentials fall back to `$XDG_CONFIG_HOME/mimirbase/credentials` (0600), and `clone` copies them into the vault.
- The remote is per device (`.mimirbase/local/remote.json`), never synced.
- The device name defaults to the host name from the operating system (Linux `/proc/sys/kernel/hostname`, else `uname -n`; Windows `COMPUTERNAME`), then `$HOSTNAME`, else `mimirbase`.

Remote MCP (SPEC 3.11+):
- A vault created on the server has no `.mimirbase/config.toml` until a client syncs one. Until then MCP answers `vault_not_initialised`. Alternatives: mimirbased initialises the vault as the agent on first MCP use, or initialises every new vault when it is created.

Remote MCP auth (SPEC 3.11):
- Client ID Metadata Documents aren't supported yet. Registration (RFC 7591) is the only way in until SSRF safeguards for fetching client metadata exist.

Session and web client (SPEC 3.10, 3.12):
- `[[` autocomplete offers only tasks that have an `@id`.
- Undo on a note that has moved on writes only if the merge is clean; otherwise it reports a conflict.
- The web app refreshes from storage on focus and on a timer.

App (SPEC 3.6, R-3.6.28–29):
- The desktop app opens the folder named on its command line (`mimirbase-app <folder>`).
- The web build reopens a vault kept in the browser's storage on the next visit; a picked folder has to be picked again after a reload.
- Quick capture in a locale without its own grammar parses with day-first en-GB (R-3.7.12; parsing is English-only at launch). Alternative: en-US for every locale without a grammar.

## Q-a. Answers

"In the report doc, I answered all questions." (product owner, 2026-11-27): every group above
"Take the recommendation", so each point stands as built (the first option where one was given),
and the markers are removed (decision
2026-11-27-the-build-assumptions-of-phases-1-and-2-are-confirmed-as-bui). Points that the same
day's answers to review questions changed follow those answers instead: symlinks are refused
(question 41), new vaults record UTC and the app shows the device's zone (question 5). One point
stays open because no option was put to the product owner: when a deleted vault's data is purged
(R-3.8.12, still marked).

## Built
