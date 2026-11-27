# Mimirbase: product and technical specification

The source of truth for behaviour. Read the relevant section before changing behaviour; update it in
the same change. `docs/decisions/` records why each rule exists.

Nothing is built yet. Sections 3.x link to the detailed design in `docs/spec/`. When an area is built,
its rules are written here with rule IDs (`R-` plus section and number) and the tests that pin
them. Text marked `(assumed <date>, not confirmed)` is a proposal awaiting the product
owner's answer, not a settled rule (`discipline assumptions` lists them).

## 0. Purpose

- **Problem:** Managing your own work means tasks in one tool and notes in another, neither of which
  agents can read and change easily. This product keeps tasks and linked notes in plain markdown
  files that people, apps and agents all work on directly, on every device, online or offline.
- **Users:** At first the product owner, for their own work. Then individuals and small teams sharing
  workspaces (vaults), on self-hosted servers or our SaaS. Agents (coding and personal assistants)
  are users too, through the files or MCP.
- **Positioning:** Mimirbase is a shared workspace where people and their agents work as equals, in
  plain files you own. Agents are first-class collaborators, not a feature inside the app: you bring
  your own (coding agents, assistants, scripts), and they work on the same files with the same
  operations as people (directly or through MCP, locally or against the server), with the same
  accountability (every change has an author, shown in the Changes feed and undoable), the same safety
  net (a clash keeps both versions) and their own identity and permissions (an agent token per vault,
  editor or read-only). Product owner, 2026-11-27: "So basically, we are AI/Agent first or AI/Agent
  first-class collaborator." Claims in user-facing copy stay within what is built (CLAUDE.md).
- **Success looks like:**
  - The product owner uses it daily as their only task manager and notebook by the end of phase 3.
  - Capturing a task takes under 3 seconds from hotkey, widget or share sheet, offline included.
  - An agent session (through MCP or by editing files) leaves the vault `mimirbase lint`-clean.
  - No edit is ever lost: every sync conflict keeps both versions.
- **Non-goals:**
  - **Obsidian compatibility.** Our own format, designed for people and agents
    (docs/decisions/2026-11-25-no-obsidian-compatibility.md).
  - **Permissions finer than a vault.** Everything in a vault is visible to all its members
    (docs/decisions/2026-11-25-shared-vaults-and-everything-in-a-vault-is-visible-to-all-it.md).
  - **End-to-end encryption in v1.** The server needs plaintext for its index, remote MCP and
    server-side agents; self-hosting covers users who need the operator to see nothing.

## 1. Glossary

| Term | Meaning |
|------|---------|
| **Vault** | A workspace: a folder of markdown files, synced as one unit and shared as one unit. Not a project. |
| **Note** | Any `.md` file in a vault. |
| **Task** | A markdown list item with a checkbox (`- [ ]`), with optional `@key(value)` tokens. |
| **Location** | The note a task's line is in. |
| **Project** | A note with `type: project` (or a folder whose `index.md` is one). Tasks belong to it per 3.1. |
| **Inbox** | The tasks with no project, and the inbox file (`Inbox.md`) where tasks with no project are captured. |
| **View** | A note containing a `query` block; notes under `views/` show in the sidebar. |
| **Member** | A user with a role in a vault. |
| **Actor** | Who made a change: a user, a device, an agent token, or an unknown external editor. |
| **Agent token** | A named, revocable credential with which an agent reads or writes a vault. |
| **Revision** | The server's ordered version number of a vault. |
| **Blob** | File content addressed by its SHA-256 hash. |
| **Base** | The version of a file a client last synced, used for 3-way merges. |

## 2. Roles and permissions

Vault-level roles:

| Action | owner | editor | viewer | agent token |
|--------|-------|--------|--------|-------------|
| Read all files, views, history | ✓ | ✓ | ✓ | per its role |
| Write files, tasks, notes | ✓ | ✓ | – | if editor |
| Undo a change in history | ✓ | ✓ | – | if editor |
| Invite and remove members, change roles | ✓ | – | – | – |
| Create and revoke agent tokens | ✓ | own tokens | – | – |
| Rename, delete or export the vault | ✓ | export | – | – |

`crates/mimirbased/src/authz.rs` decides every one of these; its tests check every role against every
row.

- **R-2.1** Every role reads the vault: its files, views and history, its name, and its members'
  handles and roles.
- **R-2.2** Owners and editors write files, tasks and notes and undo changes; viewers do not.
- **R-2.3** Only owners invite members, see and revoke invites, change roles and remove members.
  Only owners see members' email addresses.
- **R-2.4** Owners create agent tokens for the vault and see and revoke every token whose scope
  includes it. Editors create tokens with the editor or viewer role, and see and revoke only the
  tokens they created. Viewers do neither.
- **R-2.5** Only owners rename or delete the vault; owners and editors export it.
- **R-2.6** An agent token acts in a vault only when the vault is in its scope, with its own role
  but never more than its creator's current role there, and not at all once its creator is no
  longer a member. It never manages members, invites, tokens or
  the vault.
- **R-2.7** A caller with no access to a vault (not a member, or a token without it in its scope)
  gets "not found" for everything in it: the same answer as for a vault that does not exist.
- **R-2.8** A vault always has at least one owner: the last owner can be neither demoted nor
  removed. Membership changes re-check the caller's role under a lock on the vault, so concurrent
  changes cannot leave it without an owner or use a role already taken away.

Membership, roles and tokens are server state and never stored in vault files.

## 3. Domain rules

### 3.1 Vault format
[docs/spec/01-vault-format.md](spec/01-vault-format.md): layout, portable paths, notes, task syntax
and tokens, IDs, recurrence, projects and which project a task belongs to, links, `AGENTS.md`, lint.
The rules below are the binding form of the parts built in `vault-core` (`paths`, `format`, `ids`,
`model`); 01 stays the narrative. "Line" means a line's text without its terminator.

**Paths**

- **R-3.1.1** A vault path is relative, `/`-separated and made of non-empty segments. A segment may
  not be `.` or `..`, contain `\ : * ? " < > |` or a control character (U+0000–U+001F, U+007F), end
  with `.` or a space, be longer than 255 UTF-8 bytes, or be a Windows reserved name: `CON PRN AUX NUL
  COM1`–`COM9`, `COM¹ COM² COM³`, `LPT1`–`LPT9`, `LPT¹ LPT² LPT³`, compared case-insensitively on the
  part before the first `.` with trailing spaces removed (`con.md`, `Nul.tar.gz`, `aux .md` are
  reserved; `conference.md`, `com10.md` are not). A path starting with `/` is absolute and rejected.
  The control-character and 255-byte limits go beyond 01's list.
- **R-3.1.2** A path is normalised to Unicode NFC before it is checked or stored; `café.md` and
  `café.md` are the same path. Normalising a valid path again changes nothing.
- **R-3.1.3** Two different paths collide when their lowercase forms (Unicode `to_lowercase`, then
  NFC) are equal: `Notes/Plan.md` and `notes/plan.md`. Collisions are reported per group, members in
  byte order of the path.

**Notes and blocks**

- **R-3.1.4** Lines end in LF, CRLF or a lone CR; all three are read. Spans of a line exclude its
  terminator, and an edit of a line keeps the terminator it had. A UTF-8 byte order mark at the
  start of a file is invisible: the first line starts after it (so its heading, task or frontmatter
  fence reads as without it), and edits keep it. Every line the core adds to a note ends in the
  note's dominant line ending: CRLF if most of its lines that have a terminator end in CRLF, else
  LF (an empty note, or one whose only line has no terminator, gets LF; a note whose one line ends
  in CRLF gets CRLF; `format::dominant_ending`). It holds in every operation that inserts lines
  (`create_task`, `append_to_note`, a move, `promote_to_note`, a recurring task's next instance,
  `set_description`, a new frontmatter field, `lint --fix`), and for the line break added after a
  last line that had none; replaced text keeps its terminators, and a new note is written in LF
  (`ops::adopt_line_endings`, which the session applies to every operation). A whole new text
  written over a note (`write_note`) whose lines all end in LF, while the note has CR or CRLF
  terminators, keeps them: each line the new text keeps, or edits in its place, ends as it did;
  lines it adds end in the note's dominant ending (an empty line right after a lone CR ends in CR,
  so it stays a line); a text with a CR of its own is written as it is
  (`format::keep_line_endings`) (docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md).
- **R-3.1.5** A note has frontmatter when its first line (after an optional UTF-8 byte order mark)
  is `---` and a later line is `---` or `...` (trailing spaces or tabs allowed on both). The YAML
  between them is read as a mapping; if it is invalid or not a mapping the frontmatter is kept, with
  an error and no fields, and is never edited. Without a closing line there is no frontmatter. The
  body starts after the closing line.
- **R-3.1.6** Reserved frontmatter keys: `id` (a valid note id, R-3.1.28, else absent), `type`,
  `key`, `status`, `tasks_heading` (strings, else absent) and `tags`: a list of names, or one string
  of names separated by commas or whitespace; a leading `#` is
  dropped and names that break R-3.1.21 are skipped. Every other top-level key is kept as a field.
- **R-3.1.7** A note's title is the text of its first non-empty level-1 heading (ATX `# T` or setext
  `T` over `===`), inline markup removed; otherwise the file name without its extension.
- **R-3.1.8** Nothing inside a fenced code block (```` ``` ```` or `~~~`), an indented code block, an
  inline code span or HTML is a task, token, link or tag. Block structure follows CommonMark.
- **R-3.1.9** A fenced code block whose info string's first word is exactly `query` is a query block;
  its query is the text between the fences (```` ```query ```` and ```` ```query sort:due ```` are;
  ```` ```queryx ```` is not).
- **R-3.1.10** Headings are ATX (`#` to `######`) and setext. A task's heading path is the text of
  each heading above it that is not closed by a later heading of the same or a higher level,
  outermost first (`# Project` / `## Tasks` / task → `["Project", "Tasks"]`).

**Tasks**

- **R-3.1.11** A task is a CommonMark list item whose first line is: optional spaces or tabs, a
  marker (`-`, `*`, `+`, or 1–9 digits then `.` or `)`), 1–4 spaces or one tab, a checkbox `[ ]`,
  `[x]`, `[X]` or `[-]`, then the end of the line or a space or tab. The marker must be the first
  non-blank text on its line, so list items inside block quotes (`> - [ ] x`) and items that start on
  their parent's line (`- - [ ] x`) are not tasks. `- [ ]` with
  nothing after it is a task with an empty title; `-[ ] x`, `- [] x`, `- [y] x` are not tasks.
- **R-3.1.12** Status: `[ ]` open, `[x]` or `[X]` done, `[-]` cancelled. Written canonically as
  `[ ]`, `[x]`, `[-]`.
- **R-3.1.13** A token is `@key(value)` or the flag `@key` on a task line, after the checkbox. The
  key is an ASCII letter followed by ASCII letters, digits, `_` or `-`, and is case-sensitive (`@Due`
  is an unknown key). The value is the text up to the matching
  `)`, nested parentheses allowed (`@x(a (b) c)` has value `a (b) c`); `@k()` has the empty value.
- **R-3.1.14** A token must be preceded by a space or tab and followed by a space, a tab or the end
  of the line; otherwise the text is part of the title. Not
  tokens: `sam@example.com`, `@due(x).`, `@due(2026` (no closing parenthesis), `@1x`, `\@due(x)`
  (escaped), and anything inside an inline code span or a `[[...]]` wiki link. An unclosed backtick
  run or `[[` hides nothing.
- **R-3.1.15** A task's title is the line after the checkbox with every token removed: the pieces
  between tokens are trimmed and joined with one space (`Draft  copy @due(x) for #writing @p(1)` →
  `Draft  copy for #writing`). Tags and links stay in the title.
- **R-3.1.16** Known keys, in canonical order: `start`, `due`, `remind`, `every`, `p`, `est`,
  `assign`, `project`, `done`, `cancelled`, `prev`, `id` (01's token table). Every other key is
  unknown; unknown tokens are kept, with their values, in their order, through every edit.
- **R-3.1.17** Date values (`start`, `due`, `remind`, `done`, `cancelled`) are exactly `YYYY-MM-DD`,
  `YYYY-MM-DDTHH:MM` (floating), `YYYY-MM-DDTHH:MMZ` (in UTC) or `YYYY-MM-DDTHH:MM±HH:MM` (fixed
  offset), with a real calendar date, hours 00–23 and minutes 00–59. Seconds, a lower-case `z`,
  spaces or other forms are invalid. Each form is written back as it was read (`Z` and `+00:00`
  stay as written); R-3.1.62 says how times are read and which form is written. `@done` and
  `@cancelled` take every form; the app, CLI and MCP write a completion's instant in UTC
  (`2026-11-27T16:52Z`, R-3.1.46), and a date alone reads as that day. An invalid value reads as absent and is reported as an invalid token.
- **R-3.1.18** `p` is one digit 1–4; `est` is `Nh`, `Nm` or `NhMm` in whole numbers
  (`30m`, `2h`, `1h30m`; `1d` and `1.5h` are invalid); `prev` and
  `id` are task ids (R-3.1.28); `every`, `assign`, `project` must be non-empty. For a key that appears
  more than once, the first occurrence is its value; `remind` and `assign` are repeatable and read
  all occurrences in order.
- **R-3.1.19** A task's parent is the nearest enclosing list item that is a task, through any
  non-task list items in between; its subtasks are the tasks whose parent it is, in order. Its
  location is the note path, its line (1-based), the last line of its item (trailing blank lines
  excluded), and the heading path.
- **R-3.1.20** A task's description is every non-blank line of its item after the first, except the
  lines of task items nested in it. Non-task bullets and their lines nested under a task are
  description. Each line's text has the task's content
  indentation (up to the checkbox column) removed.

**Tags and links**

- **R-3.1.21** A tag is `#` preceded by the start of the line or whitespace, then segments of Unicode
  letters, digits, `_` and `-` joined by single `/`, with at least one letter overall. The longest such run is taken, stopping before `//` and dropping a
  trailing `/`. Not tags: `x#y`, `#2026`, `(#x)`, `\#x`, and `#h` inside `[[Note#h]]`.
- **R-3.1.22** Tags nest: `work/client` is within `work` and within itself; `workshop` is not within
  `work`. Comparison is exact (case-sensitive); case folding, if any, belongs to queries.
- **R-3.1.23** A wiki link is `[[inner]]` or the embed `![[inner]]`, on one line, with no `[` or `]`
  inside and a non-empty target or heading. `[[@id]]` is a task link (target `id`); otherwise
  `target#heading` splits at the first `#` into a heading link (`[[#h]]` points into the same note)
  or, without `#`, a note link; embeds keep the target and heading. Target and heading are trimmed.
  In every wiki link (note, heading, task links and embeds) the first `|` ends the target and what
  follows, trimmed, is the link's text, with its span (`text_span`, left out of the JSON without
  text): `[[Note|see this]]` (target `Note`, text `see this`), `[[Note#Plan|the plan]]`,
  `[[@t-8f2k|that task]]`. The text is what the link shows in the editor (R-3.6.19); in an embed
  it is the alt text (`![[x.png|a map]]`: target `x.png`, alt text `a map`). There is no size
  syntax: `![[x.png|300]]` is an image whose alt text is `300`, not a width. Links resolve,
  backlink and lint by the target only; renames rewrite the target and keep the text as written
  (R-3.1.49, R-3.1.59). `[[|text]]` has no target and is no link. A backslash before `[` or `!` escapes the link. (docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md)
- **R-3.1.24** A markdown link or image (inline, reference or autolink) is indexed too: a
  destination with a URI scheme (`https:`, `mailto:`) or starting with `//`, and an email autolink,
  is external; otherwise the path part is percent-decoded (`My%20Note.md` → `My Note.md`) and the
  part after `#` is a heading. Images are embeds; an image with an external destination is an
  external link marked `image` (left out of the JSON when false). The link text is kept.

**Writing**

- **R-3.1.25** Parsing never fails and never changes the text; every element carries its byte span
  in the original. All writes are span edits (`range`, `replacement`) applied to the original text:
  bytes outside every edit are copied unchanged, edits may come in any order, insertions at one
  offset apply in the order given, and edits that overlap, leave the text or split a character are
  rejected as a whole. Applying no edits returns the text byte for byte.
- **R-3.1.26** The canonical task line is: indent, marker, ` [c]` with the canonical status
  character, then ` title` if the title is not empty, then each token as ` @key(value)` or ` @key`,
  known tokens in canonical order (R-3.1.16; repeated keys keep their order), unknown tokens after
  them in their original order; no trailing space. Parsing a canonical line gives back the same
  parts.
- **R-3.1.27** Token and status edits change one task line and nothing else. Setting a token
  rewrites the first token with that key in place and removes later ones; adding appends after the
  last token with that key; a new key is inserted after the last known token ranked at or before it,
  else before the first known token ranked after it, else before the run of tokens that ends the line,
  else at the end of the line's text (before trailing spaces). Removing deletes each token with the
  spaces or tabs before it. A value with unbalanced parentheses, a line break, a backtick or `]]` is
  refused, and an edit whose result would not read back as asked is refused.

**Ids**

- **R-3.1.28** A task id is `t-` and a note id `n-`, followed by 4–8 characters from `0-9a-z`. 01
  says "base32" without naming an alphabet; any lowercase letter or digit is accepted on read so ids
  typed by hand stay valid. `t-8f2k` and `n-4k2p9x` are valid;
  `t-ABCD`, `t-abc`, `t-abcdefghi` are not.
- **R-3.1.29** New ids are 6 characters of lowercase Crockford base32 (`0-9a-z` without `i l o u`)
  from an injected random source. A candidate already in use is
  skipped; after 64 collisions the length grows by one, up to 8; after 256 candidates generation
  fails.
- **R-3.1.30** An id written more than once (a task's first `@id`, or a note's frontmatter `id`) keeps
  it on the first occurrence in path order (byte order of the NFC path), then document order with the
  note's own id first. Every later occurrence gets a new id that is not used anywhere in the vault, as
  an id, a `@prev` value or a `[[@...]]` target; only its `@id(...)` token or `id:` line changes.
  Repair is idempotent: planning again after applying it changes nothing.

**Frontmatter writes**

- **R-3.1.31** Setting a top-level frontmatter field replaces that key's lines (the key line and its
  indented or `-` continuation lines) with `key: value`, keeping the last line's terminator; or, when
  the key is absent, inserts `key: value` before the closing line; or, without frontmatter, inserts
  `---`, `key: value`, `---` at the start (after a byte order mark). The value is written plain when
  YAML reads it back as the same string (`n-4k2p9x`, `Website relaunch`), otherwise double-quoted
  with escapes (`"true"`, `"123"`, `"a: b"`). Comments and every other line are kept. Invalid YAML is
  never edited.

**Recurrence**

- **R-3.1.32** An `@every` rule is one of: `day`; `weekday`; one or more weekday names separated by
  commas (`monday,thursday`); `N` followed by `d`, `w`, `m` or `y` with `N` from 1 to 9999 (`2w`);
  `month on D` with `D` from 1 to 31; `year on MM-DD` with a date that exists in a leap year
  (`year on 02-29`); each optionally followed by `!`. Words are case-insensitive, spaces around and
  between words are ignored, and weekday names may be shortened to their first three letters. The canonical text is lowercase with full weekday names in
  week order (`Friday, mon` → `monday,friday`). `0d`, `every monday`, `month on 32`, `year on 02-30`
  are invalid.
- **R-3.1.33** The next due date counts from the task's `@due` date, or from the completion date
  when the rule ends in `!` or the task has no valid `@due`, and is strictly after it: `day` +1
  day; `weekday` the next Monday–Friday; weekday names the next
  listed day; `Nd`/`Nw` +N days/weeks; `Nm`/`Ny` +N months/years (R-3.1.34); `month on D` the next
  day `D`; `year on MM-DD` the next such date. A date from `@due` stays on its schedule even if it
  is still in the past (`@due(2026-01-05) @every(1w)` completed on 2026-11-25 → `2026-01-12`). A
  `@due` with a time keeps its time of day: a floating time as written; a time in UTC or with an
  offset its local time in the completer's zone, its date there being the date counted from, and
  the new instant is written in UTC (R-3.1.62).
- **R-3.1.34** Month and year steps clamp the day to the last day of a shorter month: 31 January
  `+1m` is 28 February (29 in a leap year), 29 February `+1y` is 28 February. The next step counts
  from the clamped date (28 February `+1m` is 28 March);
  `month on 31` keeps the 31st where it exists. `year on 02-29` falls on 28 February in common
  years.
- **R-3.1.35** When a next instance is made, `@start` and `@remind` values move by the same number
  of days as `@due` (from the old `@due`, or from the completion date without one), keeping their
  times of day (a time in UTC or with an offset its local one in the completer's zone, written in
  UTC, R-3.1.62).

**Projects**

- **R-3.1.36** A project is a folder: every direct subfolder of the projects folder (`projects` in
  `config.toml`, default `projects`) that holds a note at any depth, with or without an `index.md`,
  and any other folder whose `index.md` has `type: project`. Every note in the folder and below
  belongs to it; folders inside it are plain folders unless their own `index.md` has `type: project`,
  which makes them sub-projects. A project's title is `title:` in its `index.md`, else the folder's
  name; its `status:` comes from there too; its note is `<folder>/index.md`, which may not exist yet
  (it is created when a task or key is written into it), and it is never renamed or moved to a
  name that is not an `index.md` (R-3.10.16). A note with `type: project` that is not a
  folder's `index.md` (including a vault-root `index.md`) is not a project; notes directly in the
  projects folder belong to no project. A project's parent is the nearest project folder containing
  its folder (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
- **R-3.1.37** A project key is non-empty, without whitespace, `(`, `)`, `` ` `` or `]]`, and is
  compared exactly (case-sensitive). When several project notes
  declare the same key, the first in path order keeps it; the others are reported and resolve as
  if they had no key.
- **R-3.1.38** A project without a usable key gets one generated from its folder's name: lowercased, every
  run of characters other than letters and digits replaced by one `-`, trimmed of `-`, `project`
  if empty, then `-2`, `-3`, … until unique; explicit keys are assigned first. `Website relaunch` → `website-relaunch`. A generated key is written into the
  frontmatter only by the explicit "ensure key" operation, by `lint --fix` moving a project note
  (R-3.1.56), and by a rename or move that would change it (R-3.10.16).
- **R-3.1.39** A task's project is, first match wins: its own `@project(key)` (first one with a
  non-empty value, even if no project has that key); else its parent task's project, recursively;
  else its location: the nearest project folder containing the note; else none. A task's own token wins over its parent's project.
- **R-3.1.40** Subtasks inherit their parent's project (R-3.1.39). Links never make a task part of a
  project (`- [ ] see [[Website]]` in a daily note has no project).

**Operations** (pure functions returning span edits or new files; `vault` applies and attributes
them)

- **R-3.1.41** An operation changes nothing when it fails. Its result lists one change per file in
  path order: span edits against the text it was given, or the content of a note to create. Every
  edit is line-local: an insertion at a line boundary, a replacement of one task line's text, or a
  deletion of whole lines. Lines the operation adds end in the note's dominant line ending, a new
  note's in LF (R-3.1.4).
- **R-3.1.42** An operation that touches a task adds `@id` (R-3.1.29) when the task has none, as
  01 requires ("added lazily"). A new id is unused anywhere in the vault: as an id, a `@prev` value
  or a `[[@...]]` target. An existing `@id` with an invalid value is never overwritten: "ensure id"
  fails, every other operation goes ahead and reports it.
- **R-3.1.43** A created task is `- [ ] title` with its tokens at canonical positions and a new
  `@id`. Targets: the inbox note (end of the note; created if missing); a note (end, or end of the
  section of the first heading with that exact text); a project (its `index.md`: its section, or
  the heading named by `tasks_heading`, either added as `## …` when missing, else the end of the
  note; an `index.md` that does not exist yet is created as `# <project title>` with the task,
  docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md); a parent task (after its subtree, indented to its content
  column). The end of a section is after its last non-blank line, before the next heading of the
  same or a higher level. A missing heading is added as `## name` at the end of the note, after a
  blank line. A title with a line break, or that would read
  back differently (text that parses as a token), is refused.
- **R-3.1.44** Moving a task moves its whole subtree (subtasks, description) to the target
  (R-3.1.43), within or between notes, re-indented from the task's indentation to the target's,
  with LF line endings. Moving a task under itself or one of its own subtasks is refused.
- **R-3.1.45** Updating fields applies, in order, set, add and remove token edits (R-3.1.27) and
  title replacement on the task line only. A new title replaces the text; the tokens follow it in
  their original order and text.
- **R-3.1.46** Completing sets `[x]` and `@done(<now>)` and removes `@cancelled`; cancelling sets
  `[-]` and `@cancelled(<now>)` and removes `@done`; reopening sets `[ ]` and removes both. `<now>`
  is the instant of the completion in UTC, to the minute, `YYYY-MM-DDTHH:MMZ` (R-3.1.62), whether
  it comes from a task view, a quick action, the editor's checkbox, the CLI or MCP; MCP's
  `complete_task` with an explicit `date` writes that date. The app shows it on the viewer's clock
  ("Done today 17:52", "Done yesterday", "Done Fri 20 Nov 09:05"; cancelled likewise); a date-only
  `@done` or `@cancelled`, written by hand, by an agent or before this rule, stays valid and reads as
  that day, without a time. A tick typed by hand in the editor (`[x]` without `@done`) stays as typed
  (docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md). A task
  already in the requested status is unchanged. Only completion makes a next instance; cancelling a
  recurring task does not.
- **R-3.1.47** Completing a task with a valid `@every` and a valid (or new) `@id` inserts its next
  instance directly above its line, in canonical form: same indentation, marker, title and tokens,
  open, `@due` at the next date (R-3.1.33, counted from the completer's local completion date: the
  day the `@done` instant falls on in their zone, R-3.1.62) and `@start`/`@remind` moved (R-3.1.35), `@done`,
  `@cancelled`, `@prev`, `@id` dropped, then `@prev(old id)` and a new `@id`. Only the task line is
  repeated; subtasks and description stay with the done task.
  An invalid rule or an invalid `@id` completes without an instance, with a warning.
- **R-3.1.48** Triage of a task to project `key`: a top-level task in the inbox note moves into
  the project (R-3.1.43) and loses its `@project` token; any other task, a subtask in the inbox
  included, gets `@project(key)`, rewriting an existing one.
  "Move to project" always moves. An unknown key is refused.
- **R-3.1.49** One resolver serves operations, lint, the index, backlinks and the UI. A wiki
  target resolves to the first note in path order matching its path (with or without `.md`), else,
  for a target without `/`, its file name (with or without `.md`), else its title; paths, names and
  titles all compare NFC-folded and ignoring letter case (among paths that differ only in case,
  R-3.1.3, the one spelt as written wins); `[[#h]]` is the note itself. A markdown destination is
  relative to the linking note's folder (`..` allowed, a leading `/` is the vault root) and
  resolves by path only, as wiki paths do. Renaming a note rewrites links that point at it: wiki
  links by path or file name get the new path or name (keeping a `.md` suffix, the heading part,
  the text after `|` and `!`; a new file name another note shares is written as a path); links by title are
  unchanged; a wiki link that would resolve to a different note after the rename (one the new
  name, path or title captures from another note, or one by title the renamed note would lose to
  another note) gets the path of the note it pointed at, so every link keeps its target; markdown
  links get the new relative path, percent-encoded (an `<...>` destination keeps that form); if
  the folder changes, the renamed note's own relative links are recomputed.
  Reference-style links and destinations with a title are reported, not rewritten.
- **R-3.1.50** Renaming a project key rewrites the project note's `key:` and every
  `@project(old)` (value compared after trimming) to the new key; an invalid or taken key is
  refused. Relative paths between folders use `..` (`a/b` to `a/c/d.md` is `../c/d.md`).
- **R-3.1.51** The indexer's idempotency rule (01): every done task with a valid `@every` that no
  task in the vault points at with `@prev(its id)` gets its next instance (R-3.1.47); one without
  `@id` gets one, and one without `@done` gets `@done(today)` and counts from today. A task with an invalid `@id` is skipped with a warning. Running it
  again after applying it changes nothing. These writes are by the actor `system`.
- **R-3.1.52** Among open tasks with the same valid `@prev`, the one with the lowest `@id` (string
  order; tasks without a valid id last, then path and document order) stays; the others' lines are
  deleted, unless they have subtasks or a description, which are kept with a warning so no text is
  lost.
- **R-3.1.53** Promoting a task to a note creates a note whose `# ` title is the task title without
  tags and wiki-link brackets, in the task's folder, named after that title with unportable
  characters, and `#`, `[` and `]` (which would break the link), replaced by `-` in the file name
  only, and ` 2`, ` 3`, … added if taken (ignoring case); a name no file can have (a reserved name,
  too long) gives `Note 1.md`, `Note 2.md`, … in the task's folder; or at a given path;
  the note holds the task's description lines (indentation removed), which are deleted from the
  task. The task's title becomes `[[name]]` (`[[path]]` if another note has that name) followed by
  the old title's tags; its tokens stay. An empty title is
  refused.

**Validation** (`mimirbase lint`)

- **R-3.1.54** Diagnostics carry a stable code, a severity, the path as written, and for problems
  inside a note the 1-based line and span. Errors: `invalid-frontmatter`, `duplicate-id`,
  `unportable-path`, `case-collision`, `duplicate-project-key`. Warnings: `malformed-token`,
  `invalid-date`, `invalid-token-value`, `invalid-recurrence`, `broken-link`,
  `broken-heading-link`, `broken-task-link`, `missing-next-instance`, `unknown-project`,
  `invalid-project-key`, `path-not-nfc`, `conflict-callout`, `single-note-project` (a note with
  `type: project` that is no project under R-3.1.36). Info: `non-canonical-task`, `unused-attachment`,
  `note-outside-project` (a note directly in the projects folder), `floating-time` (a `@start`,
  `@due` or `@remind` time without a zone, R-3.1.62). A vault is
  lint-clean when it has no errors or warnings. Diagnostics
  are ordered by path, line and code.
- **R-3.1.55** Lint reports: invalid YAML; title words starting with `@` and a known key that are
  not tokens (`@due(2026`, `@p(1).`; inline code excluded); known tokens with invalid values (dates
  as `invalid-date`); unreadable `@every` rules; every later occurrence of a duplicate id
  (R-3.1.30); links to no note or file, headings the target lacks (compared ignoring case), and
  `[[@id]]` to no task; done recurring tasks missing their next instance (R-3.1.51); `@project`
  keys naming no project; project key problems (R-3.1.37); paths that break R-3.1.1, are not NFC,
  or collide by case; lines starting with `> [!conflict]` (any case); task lines not in canonical
  form; `@start`, `@due` and `@remind` times without a zone (R-3.1.62). Links to files are checked by R-3.1.59's resolution against the list of files; without a
  list, links to attachments (a target with an extension other than `.md`) are not checked.
- **R-3.1.56** `lint --fix` repairs duplicate ids (R-3.1.30), generates missing next instances
  (R-3.1.51), and rewrites every task line in canonical form (R-3.1.26), each task line at most
  once with all three applied. It also moves each single-note project to
  `<projects>/<Name>/index.md` (`Name` its file name, or its title for an `index.md`, made portable),
  links to it rewritten (R-3.1.49), after writing into it the key generated from its title when it
  has no `key:` and no project has that key, so `@project` tokens keep resolving; one whose folder is
  taken (letter case ignored) is left and still reported (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md). Everything else is left for a
  person. Fixing again after applying it changes nothing.
- **R-3.1.57** Appending to a note adds the text, with its line breaks made the note's dominant
  line ending (R-3.1.4; LF in a new note) and a final one, at
  the end of the note or at the end of the section of the first heading with that exact text
  (R-3.1.43: the heading is added as `## heading` if missing); a missing note is created. No other
  line changes.
- **R-3.1.58** The parse exposes the byte spans of block markers, for editors: each list item's
  marker (`-`, `*`, `+`, or the digits with `.` or `)`) and, for a task, its checkbox with the
  brackets (`[ ]`, `[x]`, `[X]`, `[-]`); each heading's marker (the `#` run of an ATX heading, the
  `=` or `-` underline of a setext one); each fenced code block's opening fence run and, when the
  block is closed, its closing one; and every blockquote `>` marker (none on lazy continuation
  lines). Every marker span lies on its element's line and its text is the marker. In the JSON,
  `marker_span` is always present, and `checkbox_span`, `fence_spans` and `quote_markers` are left
  out when empty.
- **R-3.1.63** The parse exposes every inline style in the body, for editors: strong (`**`, `__`),
  emphasis (`*`, `_`), strikethrough (two tildes, `~~`; a single `~` is none, as in Obsidian) and code
  spans (any backtick run), each with its span and its opening and closing delimiter runs, in order of
  their start (an outer style before one it holds). CommonMark decides what is a style; nothing in a
  code block, the frontmatter or a token value is one. Heading text, link text, links and tags read
  exactly as they did before strikethrough was recognised (the tildes are kept). In the JSON,
  `inline_styles` is left out when empty
  (docs/decisions/2026-11-27-a-formatting-toolbar-styling-on-every-edit-and-lists-that-co.md).
- **R-3.1.59** Attachments are files in the vault that are not notes and not under `.mimirbase/`. A
  link resolves to one when no note matches it, through the one resolver (R-3.1.49): a wiki target
  by path, then, without `/`, by file name with its extension (never by stem or title); a markdown
  destination by path relative to its note; NFC-folded, ignoring case. An added file goes into the
  folder `attachments` in `config.toml` names (default `attachments`; R-3.3.4) under its own name
  made portable: only the part after the last `/` or `\`, NFC, the characters R-3.1.1 forbids,
  control characters and `/ # [ ] ^` and the backtick turned into `-`, white space at both ends
  and dots at the end dropped, a Windows device name given a `_`, cut to leave room for a number, and
  `attachment` when nothing is left *(assumed 2026-11-27, not confirmed)*; a name whose embed link
  the parser would not read as a link to exactly that path (emphasis markers such as `_a_`) has
  every ASCII punctuation character but `-` and `.` turned into `-` as well (and, should even
  that fail, is `attachment` with its extension). When the name is taken
  (letter case ignored) ` 2`, ` 3`, … go before the extension. A file under the folder with exactly
  the same bytes is reused instead. The link for an added file is the embed of its full path,
  `![[attachments/receipt.pdf]]`. Deleting a note never deletes a file. Renaming a file rewrites
  every link that resolves to it (`ops::rename_file_links`): a wiki link by path gets the new path,
  one by file name the new name, or the new path when that name would resolve elsewhere; `!`, the
  heading part and link texts stay; a markdown link gets the new relative path, percent-encoded
  (reference links and destinations with a title are reported, not rewritten); a wiki link to
  another file that the new name would capture gets that file's path. Lint's `unused-attachment`
  (information, so a vault with one is still lint-clean) names each file under the folder that no
  link resolves to (docs/decisions/2026-11-27-attachments-in-the-core-one-configurable-folder-the-file-s-o.md).
- **R-3.1.60** `delete_task` removes a task's line with its subtree (description and subtasks);
  links to its `@id` are left as written.
- **R-3.1.62** Times are stored in UTC and shown in the viewer's zone (docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md). A date
  without a time is floating: the same calendar day in every zone. A time with `Z` or an offset is
  an instant: it is shown, and falls on a day, in the viewer's zone (the device's current zone in
  the app, R-3.6.32; the system's zone in the CLI; the vault's `timezone` for MCP and server-side
  work, R-3.3.4), to the minute. A time without a zone (written by hand or by an agent editing the
  file) is floating wall-clock time, shown as written in every zone; lint reports it as
  information (`floating-time`), and files are never rewritten for it. Times the app, CLI and MCP
  are given (capture, the date and time controls, `t`/`m`/`d`, a drag to another day, `set_due_time`,
  `update_task` and `create_task` values of `@start`, `@due` and `@remind`) are local times in
  the caller's zone and are written as `YYYY-MM-DDTHH:MMZ`; a value given with an offset is that
  instant, written with `Z`; a value the task already has for that key, given back (a list of
  reminders sent again), stays as written. A completion is stamped with its instant in UTC
  (`@done`, `@cancelled`, R-3.1.46) and shown, and grouped by day, on the viewer's clock. A local time a clock change skips is read as the time
  after the change, one it repeats as the first of the two. Moving a time to another date
  (`set_due`, a next instance's `@due`, `@start` and `@remind`, R-3.1.35, R-3.1.47) keeps its
  local time of day in that zone, so a 09:00 task stays at 09:00 across a change to or from summer
  time; a floating time keeps its time as written. Merge, sync and history compare values as
  written, so `T13:00` and `T12:00Z` differ (two `@done` values, R-3.4.5, compare as instants). An instant whose local date in the zone would fall
  outside the four-digit years is shown as written.
- **R-3.1.61** `set_description(task, lines)` removes the task's description lines and writes
  `lines` directly under the task line, at the indentation of its first old description line, else
  the task's indentation plus two spaces; `[]` removes the description. A line that is empty, holds
  a line break, or would not read back as a description line (a list item, which would be a
  subtask) is `invalid`, and nothing is written.

### 3.2 Queries and views
[docs/spec/02-queries.md](spec/02-queries.md): the filter language shared by the UI, CLI and MCP;
saved views as markdown. `crates/vault-core/src/query/` parses a query, prints it canonically,
resolves its relative dates and matches it against one task; the index supplies the tasks.

- **R-3.2.1** Syntax: terms separated by whitespace are ANDed; `or` (lower case only; `OR` is a word)
  between terms ORs them, and AND binds tighter (`a b or c` is `(a b) or c`); `-` directly before a
  term or a parenthesised group negates it (`-` followed by whitespace is an error); parentheses
  group. Newlines between filter lines are whitespace. A query with no terms matches every task
  (subject to R-3.2.4). Nesting of parentheses and `-` is limited to 64 levels.
- **R-3.2.2** Text: a bare word or a `"quoted phrase"` matches when it occurs, case-insensitively
  (Unicode lower case), as a substring of the task's title or its description; a phrase does not
  span the two. In quotes `\"` is a quote and `\\` a backslash; any other backslash is literal; a
  quote ends at the end of its line. A quoted value (or a `[[link]]` value) is always literal, never
  a keyword: `project:"none"` is a project named "none", `"or"` is the word.
- **R-3.2.3** A word starting with `<name>:` (an ASCII letter, then letters, digits, `_` or `-`) is a
  key term; only the lower-case keys of 02 are known, any other is an error (so `http://x` must be
  quoted). A word starting with `#` is a tag. Other words, such
  as `10:30`, are text.
- **R-3.2.4** Status: `is:open`, `is:done`, `is:cancelled`. When the filter has no `is:` term
  anywhere (under `-` and `or` too), it matches only open tasks, in every view and search.
- **R-3.2.5** Dates are local calendar days: `today` is the caller's local date (the
  viewer's timezone, in the app the device's current one, R-3.6.32; the CLI the system's;
  MCP and server-side work the vault's `timezone`). A date or floating time counts on its written
  date; a time in UTC or with an offset on its local date in the viewer's zone (a task due
  `2026-11-28T23:30Z` is due on the 29th in Paris, R-3.1.62), for every date term, overdue and
  the Upcoming day groups; only the date counts, so a task due today at 09:00 is not overdue at
  10:00. A task without the date matches only `<field>:none`, so
  `-due:today` matches it.
- **R-3.2.6** Date terms on `due:`, `start:` and `done:` (all ranges inclusive whole days): `today`,
  `tomorrow`, `yesterday` and `YYYY-MM-DD` are that day; `<`, `<=`, `>`, `>=` or `=` before one of
  them compare with it; `none` is no date; `nextNd` (N ≥ 1) is today and the N−1 days after it;
  `lastNd` is today and the N−1 days before it; `this-week` is the seven days from the latest
  `week_start` day on or before today; `overdue` (`due:` only) is every day before today. Only these
  forms are accepted. `yesterday`, and `nextNd`, `lastNd` and `this-week` on every date field, go
  beyond 02's examples.
- **R-3.2.7** Priority: `p:1` to `p:4`, optionally after `<`, `<=`, `>`, `>=` or `=`, compare the
  number (1 is highest, so `p:<=2` is p1 and p2). A task without a priority matches no `p:` term; `-has:p` finds those.
- **R-3.2.8** `#tag` matches the tag and every tag nested under it (`#work` matches `#work/client`,
  not `#workshop`), case-insensitively. A query tag must be a
  valid tag name of the format (3.1); `#2026` and `#a.b` are errors.
- **R-3.2.9** `in:<path>` matches tasks whose note path starts with it by whole segments: `in:projects`
  and `in:projects/` match `projects/a.md`, not `projects-old/a.md`; a full path matches that file.
  Paths compare exactly (case-sensitive).
- **R-3.2.10** `note:<title>` matches tasks located in the note with that title, case-insensitively.
- **R-3.2.11** `project:<key or title>` matches tasks whose project (per 3.1), or any ancestor
  project of it, has that key or title, case-insensitively; `project:none` matches tasks with no
  project (the Inbox).
- **R-3.2.12** `links:[[Note]]` (or `links:"Note"`) matches tasks that link to that note; the index
  supplies the names a link target may be matched by, compared case-insensitively.
- **R-3.2.13** `assign:me` matches tasks assigned to the caller's handle, `assign:<handle>` to that
  handle (case-insensitive), `assign:none` tasks with no assignee.
- **R-3.2.14** `vault:<name>` matches tasks in the vault of that name, case-insensitively.
- **R-3.2.15** `has:<key>` matches tasks that carry a token with that key (`@due`, `@remind`, a flag
  `@urgent`, a custom `@client(...)`), the key compared ASCII case-insensitively.
- **R-3.2.16** `field:<key><op><value>`, op one of `=`, `<`, `<=`, `>`, `>=`: the value's syntax gives
  its type: `YYYY-MM-DD` a date, `-?[0-9]+` an integer, `<H>h`, `<M>m` or `<H>h<M>m` a duration;
  anything else, and any quoted value, is text, which only `=` accepts (case-insensitive equality).
  A task matches when any of its tokens with that key has a value of the same type that satisfies
  the comparison (a due date with a time compares by its date); other values never match.
- **R-3.2.17** A line of a query whose first non-blank text is `sort:` or `group:` is a view
  parameter, not filter text. `sort:` takes comma-separated keys, each once, from `due`, `start`,
  `done`, `p`, `title`, `path`, `project`; `group:` takes one of `project`, `due`, `none`. Each may appear once; `sort:` or
  `group:` inside a filter line is an error. Without them the view decides.
- **R-3.2.18** A query that does not parse gives an error with the byte span of the offending text
  and a stable message key (`query.<kind>`, localised by the UI; English for logs and the CLI). The
  parser never panics. Every query has one canonical text (filter, then `sort:`, then `group:`, one
  line each), and parsing it gives the same query back.

#### 3.2.1 Index
`crates/vault-core/src/index/` holds every client's index in memory
(docs/decisions/2026-11-25-clients-index-in-memory-and-keep-local-history-as-files-with.md). It
does no IO; queries are evaluated over it.

- **R-3.2.19** The index holds the vault's markdown (`.md`) files; other files are ignored. Adding or
  replacing a file whose SHA-256 content hash equals the indexed one does nothing; otherwise only
  that file is parsed again. Removing a file removes everything it contributed; renaming parses it
  again under the new path. After any sequence of these the index equals one built from scratch
  from the same files.
- **R-3.2.20** Each task is read with its note, line, heading path, status, title, description, tags
  written on the task line, every token (custom fields included), `@id`, due/start/done dates (date
  part), priority, assignees and its links. A link belongs to a task when it is on the task's line
  or in its description.
- **R-3.2.21** A task's project: its `@project(key)` token, else its parent task's project, else its
  location's (the note itself if it is a project, else the nearest folder project containing it),
  with projects, their keys (generated ones included) and their nesting as 3.1 resolves them. A key
  that matches no project gives no project, so the task shows in the Inbox. A project rolls up into the project it is nested in;
  `project:` terms match that whole chain.
- **R-3.2.22** Wiki links (and embeds, and the note part of heading links) resolve by the one
  resolver of R-3.1.49: by path (with or without `.md`), then, for a target without `/`, by file
  name or stem, then by title; paths, names and titles compare NFC-folded and ignoring letter case
  (a path spelt as written first), and among equal matches the first in path order wins. A
  markdown link resolves relative to its note's folder (or the vault root with a leading `/`), by
  path only, compared the same way. `[[#Heading]]` is the note itself; `[[@id]]` resolves to the task with that id (the
  first in path order); external links and targets nothing matches resolve to nothing.
- **R-3.2.23** Backlinks to a note are exactly the links that resolve to it, from notes and tasks;
  backlinks to a task are the `[[@id]]` links carrying its id. Each names its source note, the task
  it is in (if any) and its span.
- **R-3.2.24** Full-text search covers each note's title and body (frontmatter excluded) and each
  task's title and description. Text is split into words (runs of letters and digits), compared in
  NFC lower case; a document matches when every word of the search starts one of its words.
  Results are in path order, a note before its tasks, and can be limited to notes or tasks.
- **R-3.2.25** A query returns exactly the tasks it matches. They are ordered by group, then by the
  `sort:` keys in turn, then by path and position in the note. Every key sorts ascending with
  missing values last (`p` puts 1 first); `title` and `project` (the project's title) compare
  case-insensitively, and `completed` sorts by completion (`@done`, else `@cancelled`), newest
  first, none last: by the day it falls on for the viewer, then within a day by its instant (its
  local time), latest first, a day's date-only completions after its timed ones (a date sorts before
  the same date with a time, R-3.4.5; docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md). `group: project` groups by project, ordered by project title, no project
  last; `group: due` by due date, no due date last; `group: done` by completion day, newest first,
  none last.
- **R-3.2.26** Built-in lists: the Inbox is the open tasks with no project and no `@start` after
  today (06); the agenda for `from..=to` is the open tasks due on those days, by due date then
  priority; views are the notes under the
  configured views folder (default `views/`) with each `query` block parsed or its parse error.
- **R-3.2.27** The index can be written as a cache and read back equal. A cache from another cache
  layout, vault format version or build is rejected, as is one that is unreadable or whose records
  disagree with their own text hash; a rejected cache is never partly used, and the caller rebuilds
  from the files.
- **R-3.2.28** With 10,000 notes and 50,000 tasks, building the index takes under 10 s and a query
  or search under 50 ms in a release build.

### 3.3 Agents: MCP and CLI
[docs/spec/03-agents-mcp-cli.md](spec/03-agents-mcp-cli.md): MCP tools and transports, CLI commands,
attribution, agent tokens.

#### 3.3.1 Vault folders, writes and local history
`crates/vault-core/src/vault/` opens a vault folder and is the one write path every client, the CLI
and MCP use; `crates/vault-core/src/history/` keeps the local change history
(docs/decisions/2026-11-25-clients-keep-vaults-as-real-folders-on-local-disk.md,
docs/decisions/2026-11-25-clients-index-in-memory-and-keep-local-history-as-files-with.md,
docs/decisions/2026-11-25-changes-feed-with-local-history-in-phase-1.md,
docs/decisions/2026-11-25-vault-io-cas-writes-with-a-lock-file-and-atomic-exchange.md).

- **R-3.3.1** Storage is reached through one interface over vault paths (R-3.1.1), with a native
  folder and an in-memory implementation that pass the same contract tests. Reading a missing file
  gives "none"; writing creates missing folders; a rename never replaces an existing file. Listing
  walks the whole vault in path order except `.mimirbase/local/` and the vault's temporary files, and
  reports, without failing, names that are not portable, not UTF-8 or not in NFC on disk, and
  symbolic links, which are never followed: a read, write, rename or removal by a path with a
  symbolic link (or a Windows junction) in any segment is refused with a "symbolic link" error
  (MCP and the app: `invalid`), the watcher and reconcile record nothing for it, and sync leaves
  such a file out and reports it as it does a file/folder clash. The vault's own root folder may
  be a link. The interface also makes an empty folder (with its parents), removes a folder that
  holds nothing, and lists the empty folders (those holding no file at any depth, outside
  `.mimirbase/local/`). A folder made empty stays until it is removed or the vault empties it again: a
  rename, removal or swap that takes the last file out of a folder removes that folder and every
  parent it leaves empty (outside `.mimirbase/`), on every storage; nothing else removes a folder.
  Storage that keeps files only (the server's store) cannot make an empty folder and says so (MCP
  and the app: `invalid`) (docs/decisions/2026-11-27-new-folder-makes-an-empty-folder-numeric-dates-follow-the-da.md).
- **R-3.3.2** A write never leaves a partial file: the content goes to a temporary file in the
  target's folder (named with `.mimirbase-tmp-`), is flushed to disk, renamed over the target, and the
  folder is flushed. A failed write removes its temporary file.
- **R-3.3.3** `init` writes `.mimirbase/config.toml` (R-3.3.4), `AGENTS.md` (01 "AGENTS.md": format and
  task syntax, never remove `@id`, recurrence, where to capture, files in `attachments/` linked with
  `![[attachments/<name>]]`, `mimirbase lint`), the inbox at the
  config's `inbox` path (`# Inbox`), `views/Today.md` (02's Today query), `views/Upcoming.md`
  (`has:due is:open`, sorted by due date then priority, grouped by due date: every dated open task,
  overdue ones first) and `views/By project.md` (`is:open`, sorted by due date then priority,
  grouped by project: every open task, dated or not; docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md). A file that already exists is kept as it is. Each new file is a change by the
  actor that ran `init`. `init` fails if `.mimirbase/config.toml` exists.
- **R-3.3.4** `open` reads `.mimirbase/config.toml` (TOML) with 01's keys `name`, `timezone`, `inbox` (a
  portable path), `daily_note`, `week_start` (`monday` … `sunday`) and `attachments` (a portable
  folder path outside `.mimirbase/`, a trailing `/` dropped; R-3.1.59) and `projects` (the same form;
  R-3.1.36). A missing key takes its
  default: `Vault` and `UTC`, `Inbox.md`, `daily/{yyyy}-{MM}-{dd}.md`, `monday`, `attachments`,
  `projects`. Every new vault
  records `timezone = "UTC"`, whichever client creates it (`mimirbase init`, the desktop app, the web
  build); the viewer's own zone applies to what a client shows (R-3.6.32, docs/decisions/2026-11-27-new-vaults-are-in-utc-and-the-app-shows-the-device-s-time-zo.md). Unknown keys are kept and written back unchanged. Invalid
  TOML, or a known key of the wrong type or form, is an error, never silently replaced.
- **R-3.3.5** Every write is a compare-and-swap on the file's content hash (SHA-256 of its bytes, 64
  lowercase hex digits): it names the hash it expects (or "absent" to create; deleting names the
  hash), and the new content, span edits of the expected version, or removal. If the file's hash is
  not the expected one nothing is written and the result is a conflict with the current hash and
  content. New content equal to the current content writes and records nothing. A rename expects
  the source's hash and fails as a conflict if the target exists. A rename that changes only
  letter case (R-3.1.3) goes through a temporary name in the same folder, so it works where the
  filesystem folds case; while the file has that name, `.mimirbase/local/case-rename.json` records
  where it was, and `open` puts a file a rename left there (a crash, power loss) back under its
  old name, which history still has, or beside it as `<stem> 2.<ext>`, … when another file has
  taken that name. A folder renamed only in letter case on folding storage (R-3.10.16) is recorded
  the same way, every file it has under a temporary name listed. If putting the files back fails
  (read-only storage, a permission problem), the vault opens anyway: the files keep their
  temporary names, the record stays for the next open to try again, and the error is kept for the
  caller to report as a warning, as a failed compaction's is (R-3.3.12; docs/decisions/2026-11-27-folder-case-renames-in-two-steps-project-index-notes-keep-th.md). A folder the
  vault empties (a rename, a delete) is removed on disk (R-3.3.1); a folder made empty is not.
  Files under `.mimirbase/local/` are not written through this path.
- **R-3.3.6** Retried writes re-read the file and re-run the operation on its current content (not
  the earlier edits), up to 3 retries by default, then fail with the last conflict.
- **R-3.3.7** Writers of one vault, in any thread or process, take the lock file
  `.mimirbase/local/write.lock` around each write and its history record, so they never overwrite each
  other. Against other programs the swap is atomic where the platform offers an atomic exchange
  (Linux, Android, Apple platforms): the content it replaces is the content it checked; if another
  program saved in between, its content is put back and the write is a conflict. Elsewhere, or on a
  file system that refuses the exchange, it checks the hash immediately before a plain rename, and a
  save another program makes in that short window can be replaced; a program writing into the file
  in place at the same instant can lose that write on every platform. Content a swap displaced and could not put back, a current version a conflict
  reveals, and a version a write is about to replace, are recorded first as a change by `external`
  when history has not seen them, so history keeps every version the vault has seen and each
  record's before-hash is the previous record's after-hash.
- **R-3.3.8** An actor is written `user:<id>`, `device:<id>`, `agent:<name>`, `app`, `cli`, `system`
  or `external`; the id or name is 1 to 128 bytes without whitespace or control characters.
- **R-3.3.9** History lives in `.mimirbase/local/history/`: `log.jsonl` holds one JSON object per line
  per change, with `id` (`c-`, 12 hex digits of Unix milliseconds, 10 random hex digits), `time`
  (RFC 3339, UTC), `actor`, `op` (`create`, `modify`, `delete`, `rename`), `path`, `from` (renames
  only), `before` and `after` (content hashes, `null` for absent), and optionally `undoes`,
  `merged` and `merge` (a sync merge's decisions, R-3.4.24); fields a reader does not know are kept
  with the record; `blobs/<hash>` holds each content once. A write's blobs are stored before its record is
  appended, in one write, under the write lock, so the log order is the write order. Readers read
  only what was appended, leave an unterminated last line for later, skip and count lines they
  cannot read, and start over when another process rewrote the log.
- **R-3.3.10** History can be listed by time (at or after), actor and path (a rename touches both
  paths), oldest first. The changes feed groups the changes per actor: a change joins its actor's
  latest group when it is at most the window after that group's last change, even with other
  actors' changes in between; groups list their changes and files and come newest first.
- **R-3.3.11** Undoing a change restores its before-version (removing a created file, renaming a
  renamed file back) as a new change by the undoing actor that names the undone one, but only if
  the file still has the change's after-version. Otherwise nothing is written and the result is
  "moved on" with a unified diff from the after-version to the current content; a 3-way merge can
  be passed in to revert the change on top of the current text instead (the merge module's `undo3`).
- **R-3.3.12** Compaction keeps every change younger than 30 days as it is (configurable). Older
  changes are merged per file and UTC day into one record from
  the first change's before-version to the last change's after-version, with the last change's
  id, time and actor, the number of changes merged and the merge decisions of all of them
  (R-3.4.24); a merged record that ends where it started is dropped, unless the changes it
  merges carry merge decisions: then one record with the same before and after keeps them, so the
  losing values are never lost (decision 2026-11-27-the-sync-merge-records-its-losing-values-in-history).
  Renames are kept as they are. Lines compaction cannot read (a newer version's records, or
  damage) stay verbatim in their place, with the blobs they name as `before` or `after`; a record with fields it does not know
  keeps them and is never merged into another. Blobs no remaining record refers to are removed;
  the ones a compaction could not remove (a removal failed, or the process ended) are noted in
  `.mimirbase/local/history/unreferenced` before the log is rewritten, and the next compaction removes
  them (decision 2026-11-27-history-compaction-notes-the-blobs-it-removes-before-rewriti).
  Compaction runs when a vault opens, at most once a day (the time it last looked is in
  `.mimirbase/local/history/compacted`), when the oldest record is older than the retention period; a
  failed compaction leaves history as it was and never stops the vault opening; the CLI, the
  desktop app and `mimirbased` log it as a warning. `mimirbase history
  compact` runs it at once (decisions
  2026-11-27-history-compaction-keeps-what-it-cannot-read and
  2026-11-27-history-compaction-runs-at-vault-open-at-most-once-a-day).
- **R-3.3.13** The native watcher waits until the folder has been quiet for the debounce interval
  (150 ms by default), then checks each touched file once: if its content differs from history's
  newest record of it, it records and reports a change by the watcher's actor (`external`, or the
  actor `mimirbase watch --as` names). Writes through any vault, in any process, are in history already
  and are not reported. A save through a temporary file and a rename is one change of the target;
  a removed or moved-in folder covers the files in it; after an event overflow the whole vault is
  reconciled. It ignores `.mimirbase/local/`, temporary files, names ending in `~`, and hidden names
  and folders outside `.mimirbase/` (`.git/`, `.DS_Store`, editor swap files).
- **R-3.3.14** The vault takes its clock and randomness from its environment. On native platforms
  and the web, ids are seeded from the operating system's randomness (`getrandom`, which uses
  `Crypto.getRandomValues` in browsers); tests inject a fixed clock and a seeded generator.
#### 3.3.2 MCP server
`crates/vault-mcp/`: the tools of 03 over one open vault (`VaultService`, transport-independent) and
the rmcp server that exposes them (`McpServer`), on stdio through `mimirbase mcp` and, later, over HTTP in
`mimirbased`.

- **R-3.3.40** The server offers the tools `list_vaults`, `query_tasks`, `get_task`, `create_task`,
  `capture`, `update_task`, `complete_task`, `move_task`, `search`, `read_note`, `write_note`,
  `edit_note`, `append_to_note`, `add_attachment`, `list_attachments`, `get_backlinks`, `agenda` and
  `recent_changes`, each with a JSON
  schema of its arguments; unknown arguments are rejected. A result is JSON (as structured content
  and as text). A failure is a tool error whose structured content is `{"error": {"code",
  "message", "data"?}}`, with the code one of `invalid_input`, `invalid_query`, `not_found`,
  `rev_mismatch`, `conflict`, `partial_write`, `read_only`, `unknown_tool`, `vault_error`. A note's
  `rev` is the hex SHA-256 of its content (R-3.3.5). Each tool is annotated: `readOnlyHint` for the
  read tools (R-3.3.42), and `destructiveHint` true only for `write_note` and `edit_note`, which
  can replace or delete a note's text, so a client may ask the user before those calls; every other
  tool says false (history and undo, R-3.3.60, make the rest easy to reverse).
- **R-3.3.41** Every write is attributed to `agent:<name>`, the name being the MCP client's
  `clientInfo.name` with whitespace and control characters replaced by `-` and cut at 128 bytes, or
  `agent:unknown` when it is empty. `assign:me` in queries means that name.
- **R-3.3.42** A read-only server (a viewer, `mimirbase mcp --read-only`) lists only `list_vaults`,
  `query_tasks`, `get_task`, `search`, `read_note`, `list_attachments`, `get_backlinks`, `agenda` and
  `recent_changes`, and refuses every other tool with `read_only` without writing.
- **R-3.3.43** A write with `expected_rev` fails with `rev_mismatch` when the note's rev differs,
  returning the note's path, current rev (`null` if it does not exist) and content, and writes
  nothing. `write_note` replaces a whole note and needs `expected_rev` when the note exists (without
  it the call is a `rev_mismatch`); `edit_note` applies `{find,
  replace}` edits, each `find` non-empty and occurring exactly once in the same version, without
  overlaps (`not_found` if absent, `invalid_input` if repeated); writing content equal to the
  current content changes nothing. `write_note` content with LF line endings only keeps a CRLF
  note's endings on the lines it keeps or edits (R-3.1.4).
- **R-3.3.44** Task and note writes run the core's operations (R-3.1.41 to R-3.1.57), so they change
  only the lines they are about and keep unknown tokens and `@id`s, and apply their span edits with
  compare-and-swap writes (R-3.3.5). When a file changed since it was read and nothing was written
  yet, the operation runs again on the new content, up to 3 times, then fails with `conflict`. An
  operation that changes several files writes new files first, then edits, then edits that remove
  text, so a conflict part-way (`partial_write`, listing the files written) can duplicate a moved
  task but never lose it.
- **R-3.3.45** `create_task` reads `@key(value)` tokens in its `text` and adds `fields` (a string
  value, a number, or `true` for a flag); it writes to the inbox, a `note` (and `heading`), a
  `project` (by key, else by title or folder name ignoring case and accents, R-3.7.15; R-3.1.43) or
  `under` a task, with a new `@id`. `capture` parses natural language
  (section 3.7) in the given locale (`en-US` by default) and saves it as R-3.10.8 does: to the
  project named with `#Name` (created when new; the result's `created_project` names its key), or
  to the project or note (R-3.1.49) named with `>Name`, failing with `not_found` if neither
  exists, else to the inbox. `update_task` replaces the title and sets (string or number), flags (`true`) or removes
  (`null`) fields. `complete_task` takes an optional `date`, written as that date; without
  one it writes the completion's instant in UTC (R-3.1.46), and a next instance counts from its day
  in the vault's timezone (UTC if unknown). Times given to `create_task`, `capture` and `update_task` are local
  in the vault's `timezone` and stored in UTC, a time with `Z` or an offset being that instant
  (R-3.1.62); the tool descriptions say so. Results give values as written: `query_tasks` and
  `agenda` hits carry `due` (the day in the vault's zone), `due_value` (as written) and
  `due_local` (`YYYY-MM-DDTHH:MM` in the vault's zone, for a due with a time); `get_task` adds
  `timezone` and `local`, each `@start`, `@due` and `@remind` instant in that zone (the session's;
  the vault's, UTC if unknown, when the session's zone has no IANA name, so the name always fits).
- **R-3.3.46** Every note is a resource `vault://<vault name>/<path>` (both percent-encoded except
  letters, digits and `-._~`; the path also keeps the `/` between its folders, while a `/` in the
  vault name is encoded as `%2F`), `AGENTS.md` included, read as `text/markdown`; a URI of another
  vault or a missing note is "resource not found".
- **R-3.3.47** The prompts `daily-review`, `weekly-review` and `triage-inbox` return one user
  message that tells the agent which tools to call and to ask before writing; an optional `focus`
  argument adds "Focus on `<focus>`.".

- **R-3.3.48** Each request is resolved to a caller: an actor and the vaults in scope, each with an
  id, a name and whether it is read-only (stdio: one vault, id = its name, writable unless
  `--read-only`, the actor from R-3.3.41, re-read from the files before each request; `mimirbased`:
  from the request's credentials). `tools/list` gives the read tools, and the write tools when a
  vault in scope is writable. Every tool but `list_vaults` takes an optional `vault` (an id),
  needed when more than one vault is in scope (`invalid_input`); a vault out of scope is
  `not_found`, a write to a read-only vault is `read_only`. `list_vaults` returns each vault's id,
  name, `read_only`, inbox and timezone; resources are `vault://<id>/<path>` across the vaults in
  scope. A vault with no `.mimirbase/config.toml` is the error `vault_not_initialised`. A request
  opens (and re-reads) only the vaults it uses: a tool call the one it names or the caller's only
  vault, `list_vaults` none (each vault's settings are read without opening it), resources every
  vault in scope (docs/decisions/2026-11-27-mcp-opens-only-the-vault-a-call-uses.md).
- **R-3.3.49** `add_attachment` takes `note`, `file_name`, `content_base64` (standard base64, at most
  5 MiB decoded, checked before decoding; larger is `invalid_input`) and an optional `heading`; it
  adds the file as R-3.10.10 does and appends its link to the note as a line of its own (R-3.1.57:
  a missing note or heading is created), as the agent, and returns `path`, `link` and the changes.
  A note path that is not a note is refused before the file is written. `list_attachments` (a read
  tool) takes an optional `note` and returns `attachments`, each `path`, `size` and `linked_from`
  (R-3.10.11); no tool returns a file's bytes (docs/decisions/2026-11-27-attachments-in-the-core-one-configurable-folder-the-file-s-o.md).

#### 3.3.3 Command-line tool
`crates/vault-cli/`: the `mimirbase` binary. Its task and note commands call the MCP tools
(R-3.3.40 to R-3.3.45) as the actor `cli`, so both routes write the same way. Text output is English.

- **R-3.3.53** Exit codes: 0 success; 1 the command failed (not found, invalid input, a rev
  mismatch, an existing vault or project); 2 invalid usage; 3 no vault, or a vault that cannot be
  opened or read; 4 a write that kept conflicting, an undo of a file that moved on, or a sync that
  stayed busy; 5 `lint` found errors or warnings; 6 the server cannot be reached or failed (a
  server that refuses the request, such as a wrong password, is 1). Errors go to stderr as
  `error: <message>`.
- **R-3.3.54** The vault is `--vault <path>`, else the nearest folder at or above the current one
  that has a `.mimirbase/` folder.
- **R-3.3.55** Every read command (`ls`, `show`, `search`, `lint`, `history`) and every write
  command prints JSON with `--json`: the tool's result for task commands.
- **R-3.3.56** `mimirbase init [path] [--name] [--timezone]` creates the folder if needed and the vault
  (R-3.3.3) as the actor `cli`; the name defaults to the folder's name and the timezone to `UTC`
  (an unknown IANA zone is refused); an existing vault is exit code 1.
- **R-3.3.57** `mimirbase add <words…> [--locale]` captures (R-3.3.45); `mimirbase ls [query] [--sort]
  [--limit]` lists tasks (default query `is:open`, limit 100); `mimirbase show <id>`; `mimirbase done <id>
  [--date]`; `mimirbase edit <id>` with `--title`, `--due`, `--start`, `--p`, `--project`, `--set
  key=value` or `--set key` (a flag) and `--unset key`, applied in key order, and at least one of
  them (else exit code 2); `mimirbase search <words…> [--kind notes|tasks|all]`. These commands work
  in the system's time zone (R-3.1.62): times given are local there and stored in UTC, `ls` shows
  a due time on that zone's clock (`due 2026-12-01 15:00`) and `show` each time in UTC also as
  local (`due: 2026-12-01T14:00Z (2026-12-01 15:00 local)`); `mimirbase mcp` serves in the vault's
  `timezone`, as the server does.
- **R-3.3.58** `mimirbase project new <name> [--key]` creates a project folder: `<projects
  folder>/<name>/index.md` (R-3.1.36), the name's unportable characters replaced by `-` in the
  folder's name (a name with no character a file name can use gives `Untitled`, then `Untitled 2`,
  `Untitled 3`, … when that folder holds a note), holding `# <name>` as typed, after a frontmatter
  `key:` only when `--key` is given or the key the folder's name gives is taken already (then the
  free key, `-2`, `-3`, … , is written, so path-order numbering never hands it another project's
  key, nothing is renumbered and the key reported is the project's); otherwise the key comes from
  the folder's name (R-3.1.38) (docs/decisions/2026-11-27-renames-keep-project-keys-and-note-titles-new-projects-write.md). A taken
  key, a project of that name (its title, folder name or key, ignoring case and accents), or a
  folder already holding a note (ignoring letter case) is exit code 1. The app's "New project" and
  a new `#Name` in capture (R-3.7.15) create projects the same way (`create_project`; a taken name
  is `invalid`). Single-note projects are gone, so `--single` is too (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
- **R-3.3.59** `mimirbase lint` prints every diagnostic as `<path>[:<line>]: <severity> <code>:
  <message>` and a count of errors and warnings, checking every file the listing found (and the
  names it skipped); `--fix` first applies `lint::fix` (R-3.1.56) as the actor `cli`. With
  `--json` it prints `{problems, diagnostics}`, and with `--fix` also `fixed`: the write's result
  (R-3.3.55), whose `changes` name each rewritten file and the change id `mimirbase undo` takes.
- **R-3.3.60** `mimirbase history` (alias `changes`) lists changes oldest first, filtered by `--actor`,
  `--since` (RFC 3339) and `--path`, the newest `--limit` (default 50); `mimirbase undo <change>` undoes
  it as the actor `cli` (R-3.3.11), printing the diff and exiting with 4 when the file moved on.
  `mimirbase history compact` applies the retention rules now (R-3.3.12) and prints how many records
  there were before and after, the blobs removed and the unreadable lines kept.
- **R-3.3.61** `mimirbase login <server> [--email] [--device-name]` logs in (`POST /auth/login`, the
  password from `MIMIRBASE_PASSWORD`, else typed at a `Password:` prompt that does not echo when stdin
  is a terminal (Linux, macOS and Windows), else the first line of stdin; the device name defaulting
  to the host name) and keeps the device token, device id and device name for that server (the URL without a
  trailing `/`) in the OS keychain (service `mimirbase`, account the server URL). Without a
  keychain (or with `MIMIRBASE_KEYRING=off`) they go to a credentials file only its owner can read
  (mode 0600 on Unix; on Windows an access list with only the current user, set with `icacls
  /inheritance:r /grant:r` before the token is written, and nothing is written if that fails), with
  a warning on stderr: the vault's `.mimirbase/local/credentials` when a vault is in
  scope, else `$XDG_CONFIG_HOME/mimirbase/credentials`. Lookup tries the
  keychain, the vault's file, then the user's file.
- **R-3.3.62** A vault's remote is `.mimirbase/local/remote.json` (`server`, `vault_id`), per device and
  never synced. `mimirbase remote add <server>/<vault-id>` sets it (the URL must be `http(s)://`, the id
  1 to 64 of `A-Z a-z 0-9 _ -`); a vault that already has one is exit code 1.
- **R-3.3.63** `mimirbase clone <server>/<vault-id> [path]` needs an empty or missing folder (default
  the vault id) and the server's credentials; it writes the server's `.mimirbase/config.toml` byte for
  byte (a default config named after the id when the server has none), the remote, and a copy of
  the user-file credentials into the vault, then runs one sync. If that sync fails, the vault is
  left as set up (nothing is deleted) and the error ends with "the vault is set up; run `vault
  sync` in <path> to finish".
- **R-3.3.64** `mimirbase sync` runs one round of the sync client (R-3.4.26) with the remote and the
  stored device, and prints the revision and the files updated, merged and pushed, then one line
  per file left out (R-3.4.22): too large ("make it smaller to sync it") or with a name the server
  or another device cannot use ("rename it to sync it"); `--json` gives them as `skipped` and
  `too_large`.
- **R-3.3.65** `mimirbase watch [--as actor]` records outside edits as the actor (default `external`;
  R-3.3.13) and, when the vault has a remote, keeps the sync loop running, pushing after each
  recorded edit; it prints `changed <path> (<actor>)` per edit and each round's result, and stops
  cleanly with exit code 0 on Ctrl-C or SIGTERM, printing `Stopped`.
- **R-3.3.66** `mimirbase token create --name --role viewer|editor [--vault-id …]` creates an agent
  token on the remote's server (`POST /agent-tokens`) for the remote's vault (or the given ids)
  and prints it once; another role or a name the server refuses is exit code 1.
- **R-3.3.67** The CLI logs with `tracing` to stderr only, at the level `MIMIRBASE_LOG` sets (default
  `warn`); stdout carries only the command's output, so `--json` output stays parseable at any log
  level. It exports no traces or metrics: E9's export is for server processes and jobs, and the CLI
  (including `mimirbase mcp` and `mimirbase watch`, which run for one local user) is not one.
- **R-3.3.68** `mimirbase attach <file> --note <note> [--heading <h>]` copies a file of at most 32 MiB
  (larger is exit code 1, before it is read) into the attachments folder as R-3.10.10 does and
  appends its link to the note (created if missing) as `cli`, printing `Attached <path> to
  <note>`; `--json` gives `path`, `link` and `note`. `mimirbase attachments [--note <note>]` lists the
  files that are not notes, one per line with the size and the notes linking to it (`--json`:
  `attachments` as in R-3.3.49). `mimirbase lint` adds `unused-attachment` for the vault's attachments
  folder (R-3.1.59) (docs/decisions/2026-11-27-attachments-in-the-core-one-configurable-folder-the-file-s-o.md).
- **R-3.3.69** `mimirbase note new <title> [--folder <folder>]` creates a note as R-3.10.15 does, as
  `cli`, printing `Created <path>`; `--json` gives `path` and `change`.
- **R-3.3.70** `mimirbase folder new <path>` creates an empty folder as R-3.10.15 does, printing
  `Created <path>`; `--json` gives `path` and `change` (null: no file is written). A folder that
  exists, holding a file or empty, is a conflict (exit code 4).

### 3.4 Sync
[docs/spec/04-sync.md](spec/04-sync.md): revisions, per-file compare-and-swap, the task-aware merge,
conflicts, history and undo. The merge is `vault-core::merge` (pure; edit times, actors and the
time zone for labels come in with the call); the rules below are its binding form, with the winner
rules from docs/decisions/2026-11-25-merge-winner-rules-and-history-retention.md and the diff choice
in docs/decisions/2026-11-25-merge-uses-its-own-diff-over-atoms-instead-of-diffy.md.

**Merging a note** (`merge3(base, local, remote)`)

- **R-3.4.1** If local equals remote, or remote equals the base, the result is local byte for byte;
  if local equals the base, it is remote. So merging a text with itself gives it back.
- **R-3.4.2** The versions are compared as atoms: lines with their terminators, except that a
  top-level frontmatter entry with its continuation lines is one atom and a task line compares by
  the task it is (R-3.4.3). Atoms no side changed keep their bytes, terminators included. A last
  line without terminator compares as if it ended like the line before it; a line that ends up
  followed by another gets an LF, and a lone CR is never joined with a following LF.
- **R-3.4.3** Tasks are matched across versions by `@id` (an id carried by exactly one task of each
  version). The rest are matched in this order: the identical line; the same title in the same
  section (heading path); the same title anywhere; then, within a section, a similar title: the
  Sørensen–Dice coefficient of the lowercase character bigrams of the titles is at least 0.6, best
  first, nearest line on ties. Tasks with different ids are never matched, and a task whose id the
  other edited version also has (and the base does not) is one both sides added. A section with more
  than 40 000 base × side pairs of unmatched tasks skips the similarity step. Unmatched tasks compare
  as lines.
- **R-3.4.4** A task line both sides changed is merged field by field: the prefix (indentation and
  list marker), the completion (status with `@done` and `@cancelled`), the title, and each other
  token key. A field one side changed takes that side's value. The merged fields are written onto
  the input line that needs the fewest field edits (the base on a tie, then the byte-smaller line)
  with the format's single-line edits (R-3.1.27); a line that already has them is taken as it is.
- **R-3.4.5** When both changed the completion: a closed task (done, or cancelled) beats a reopened one; two completions with different `@done` values
  keep the later one (a date sorts before the same date with a time; `Z` and offset values compare
  as instants, R-3.1.46); otherwise (done against
  cancelled) the later edit wins.
- **R-3.4.6** When both changed `@start`, `@due` or `@p` differently, the side with the later edit
  time wins; so do the other single-valued known keys (`@every`, `@est`, `@project`, `@prev`,
  `@id`) and the prefix. On equal times the side whose value's text sorts higher wins, so both devices agree.
  Every field a rule decided is reported with the kept and the lost value, for history.
- **R-3.4.7** `@remind`, `@assign` and unknown keys are sets: a value either side removed is
  removed and a value either side added is added; their order and repeats carry no meaning.
- **R-3.4.8** A title both sides changed is merged word by word (words split at spaces, 3-way). If
  the words clash, the local title stays and a conflict callout with the remote task line goes right
  under the task line, indented to the task's content, so the quote is part of the task.
- **R-3.4.9** A stretch one side deleted and the other edited keeps the edited text: tasks with
  their subtrees, frontmatter entries, and plain text alike; each is reported. When the deletion was part of a wider change, the edited task's
  subtree, with its deleted ancestors, is kept before the rest of the stretch. A deletion of
  something the other side did not edit stands; for a task, that removes the task's own line, and
  the lines under it merge as any other lines, so what the deleting side kept there survives. A task one side moved goes where that side moved it,
  with the other side's field edits; if both moved it to different places it is kept at both.
- **R-3.4.10** Other text is merged as a line diff3 over the atoms. A stretch one side changed takes
  that side; one both changed identically is taken once. When both changed it differently, the lines
  both put at its start and end are kept once; if what is left is empty on one side, or both sides
  only inserted at the same place, both are kept, the byte-smaller first so the result does not
  depend on which side is local. Otherwise the local text stays and the remote text follows in a conflict callout.
- **R-3.4.11** Frontmatter is merged by key: entries match by key wherever they are, a key one side
  changed, added or removed follows that side, and different keys both sides changed are all kept.
  The same key changed differently keeps the local entry, and the remote entry goes in a conflict
  callout right after the frontmatter, never inside it; so do other clashing lines inside the
  frontmatter. If any version's frontmatter is invalid YAML, the frontmatter is merged as lines.
- **R-3.4.12** Recurrence duplicates: when each side added open tasks with a valid `@id` carrying
  the same `@prev(id)`, the one with the lowest id (byte order) is kept and the other side's are
  dropped with their subtrees; each drop is reported with its text, for history. Tasks the base
  already had, closed ones and ones without an id are left alone.
- **R-3.4.13** A conflict callout is `> [!conflict] Remote version — <remote actor>, <YYYY-MM-DD
  HH:MM>` (the remote edit time in the call's time zone; control characters in the actor become
  spaces), then each remote line as `> line` (`>` for an empty one), all ending in LF, placed after
  the local text of the stretch. A blank line separates it from a following non-blank line and from
  a following callout. Tasks and frontmatter entries that are in the result anyway are left out of
  the quote; a task the remote side moved into the stretch, and that is nowhere else, is written as a
  task, with its subtree, before the callout. A callout that would quote only blank lines is not
  written. Each callout is reported with its kind and 1-based line.
- **R-3.4.14** The merge never panics and never drops text (E13): every line either side added is
  in the result, quoted in a callout, or, for a field value lost to R-3.4.5 or R-3.4.6 or a task
  dropped by R-3.4.12, reported in the result.

**Attachments and undo**

- **R-3.4.15** A file that is not a note is merged whole: if one side equals the base, or both are
  equal, that content; otherwise the later edit wins (equal times: the greater content) and the
  losing content is kept next to it as `<stem> (conflict YYYY-MM-DD).<ext>` (no extension: without
  it; `.hidden` has none), dated by the losing edit in the call's time zone, then `(conflict YYYY-MM-DD 2)`, `3`, … while the name is taken. A stem too
  long for the segment limit is shortened, and the extension dropped if even that does not fit.
- **R-3.4.16** Undoing the change `before → after` on top of `head` is `merge3(after, head,
  before)` with the undoing actor as the remote side: edits made since are kept, and clashes follow
  the rules above.

#### 3.4.1 Sync client
`crates/vault-core/src/sync/` is every client's sync (04 "Protocol"; server side in 3.9): the wire
types shared with `vault-store` and `mimirbased` (`sync::wire`, one definition, E2), the client state
machine over a transport trait, an HTTP transport (feature `http`) and an in-process server for
tests, and a runner thread for native clients.

- **R-3.4.20** Revisions, blob hashes (SHA-256, 64 lowercase hex digits), vault ids, store paths,
  actors, changes and manifests have one definition, used by the client, the store and the server,
  with the JSON shapes of R-3.5.3. A change's optional `client_change_id` is left out when absent. A
  manifest applies a change's ops in order, each against its base hash, all or nothing. Clients and
  the store read an op leniently, ignoring fields they do not know, so a newer server's changes
  still sync; `mimirbased` reads a push's ops strictly and refuses an unknown field (400
  `invalid_body`) (decision 2026-11-27-sync-ops-tolerate-unknown-fields-when-read-pushes-stay-stric).
- **R-3.4.21** The client's state is `.mimirbase/local/sync/state.json`: the last pulled revision and the
  bases, which are exactly the server's files (path → hash) at that revision; the base contents are
  kept in `.mimirbase/local/sync/blobs/<hash>` for 3-way merges, and those no base refers to are
  removed. It is written atomically after every pull. One client syncs a vault at a time.
- **R-3.4.22** The local changes are the synced files that differ from their bases, found by a scan:
  a new file is a put with no base, a changed file a put with its base, a missing file a delete,
  and a delete plus a new file with the same content a rename. Synced files are those the watcher
  records (R-3.3.13); names a listing cannot use are reported and left out, and so is a new path
  the server would refuse (R-3.9.5), such as a file where another file needs a folder or inside a
  path that is a file: like a letter-case twin (R-3.1.3), it stays only on this device, reported as
  skipped on every round until it is renamed (decision
  2026-11-27-file-folder-clashes-are-left-out-like-case-twins). A file whose content the server
  refuses as too large (413, R-3.9.2) is reported as skipped and too large and left out of every
  later push of that client; it keeps its base, so it is never pushed as a delete, and the rest
  still syncs (decision 2026-11-27-a-file-too-large-for-the-server-is-skipped-and-reported). Edits made offline are
  simply pending until the next push; their number is the pending count. A scan does not read a
  file again whose settled stamp (size, modification and status-change time, file identity) is the
  one it had when it last matched its base; where the platform has no status-change time or file
  identity, every file is read (decision 2026-11-26-session-re-reads-stamps-only-for-refresh-with-ctime-and-file).
- **R-3.4.23** A pull reads the changes after the last revision page by page up to the head and
  replays them on the bases; if they do not continue the bases (a restored server, a stale state),
  or a push conflicts though the log has nothing new, the head's manifest is taken instead. Each
  file whose base changed is then brought up to date: unchanged here, the remote version is written
  (as the remote change's actor in local history); equal to the remote version, nothing; deleted
  there and edited here, the edited file stays (and is pushed again); deleted here and edited there,
  the remote version comes back; a remote rename moves the local file when the new path is free.
  Every write is a compare-and-swap (R-3.3.5), and a file edited during the pull is decided again.
- **R-3.4.24** A file both sides changed is merged: notes with `merge3` (base, local, remote;
  R-3.4.1 to R-3.4.14), unresolved hunks as conflict callouts; other files with `merge_binary`
  (R-3.4.15), the losing version written as the conflict copy. The local side is this device's
  name and its last recorded edit time, the remote side the change's actor and timestamp, and times
  are shown in the vault's time zone. The merge is written as this device (`device:<id>`) and pushed
  with the next push. Its history record carries `merge`: the task fields a winner rule decided,
  with the kept and losing values (R-3.4.6), and the dropped recurrence duplicates with their text
  (R-3.4.12); when this side won everything and the file stays as it is, a record whose before and
  after are the same carries them, shown in the changes feed as a
  modification by this device (assumed 2026-11-27, not confirmed) (decision
  2026-11-27-the-sync-merge-records-its-losing-values-in-history).
- **R-3.4.25** A push uploads the blobs the server lacks (asking which first), then posts the ops
  (at most 1000, and no more than fit the server's 1 MiB push body; the rest follow in the next
  push) with a client change id: up to 64 characters of the device id, `-`, 32 random hex
  digits. The id is saved before the push with a hash of the ops and reused only for exactly those
  ops, so a push whose answer was lost is replayed by the server, not committed twice. Committed:
  the client pulls. A compare-and-swap conflict: it pulls (merging), then pushes again. Missing
  blobs: it uploads them and pushes again. A 422 `invalid_path` (a change since the pull made a
  path unusable): it pulls and pushes again, leaving that path out; if the pull brought nothing new,
  the refusal is the round's error. After 5 attempts the round fails as busy. Conflicts, missing
  blobs and refused paths use up attempts; a committed batch with more ops waiting behind it does
  not, so one round pushes a vault of any size; a committed push that carried every pending op and
  still leaves changes (a file edited during the round) does, and so does a file refused as too
  large a second time in the round under new content (decision
  2026-11-27-committed-push-batches-do-not-use-up-sync-attempts). The round lists the local
  changes once and pushes them batch by batch, reading each batch's contents as it uploads and
  asking the server only about that batch's blobs; it lists them again after a conflict, a
  refusal, a pull that brought another device's change, or the last batch (decision
  2026-11-27-a-sync-round-lists-its-changes-once-and-reads-each-batch-as-).
- **R-3.4.26** A round is pull, then push; rounds of one client never overlap. The status is idle,
  syncing, synced at a revision, offline with the pending count (the server cannot be reached, or
  answers 5xx or 429), or error. A failed round changes no file and no state beyond what it
  completed. The native runner syncs at start, on every `head`, `rev` or `resync` event, after a
  local edit with a 1 s debounce, and after a failure a retry can mend (the server cannot be reached
  or answers 5xx or 429, busy, or a local storage error) with a backoff from 1 s doubling to 60 s;
  an authentication, permission or protocol error, or any other refusal, is not retried until the
  next edit or server event (decision
  2026-11-27-the-sync-runner-retries-busy-and-local-io-failures); the
  event stream reconnects after it ends, with a wait from 1 s doubling to 60 s that starts over
  only after a stream delivered more than its opening `head` (an event or a keep-alive).
- **R-3.4.27** Wire actors are `user:`, `device:` and `agent:`; local history adds `app`, `cli`,
  `system` and `external`. Pulled changes are recorded locally as their wire actor; the local-only
  kinds map to the pushing device, `device:<id>`, matching how the server records a device token's
  push as its user and device (R-3.9.8).
- **R-3.4.28** The transport is one interface (head, changes, manifest, blobs, missing blobs, push,
  events) with the semantics of R-3.9.2 to R-3.9.12; over HTTP it sends the device or agent token as
  `Authorization: Bearer` and maps 401 to unauthorized, 403 and 404 to forbidden, 409
  `cas_conflict` to the conflicting paths, 422 `blobs_missing` to the missing hashes, connection
  failures to offline, and reads `GET /events` as server-sent events. The token never appears in
  debug output.
- **R-3.4.29** Binary files sync whole: a clash keeps the winner at the path and the loser as the
  conflict copy, on every device.

### 3.5 Server, storage, hosting and sharing
[docs/spec/05-server.md](spec/05-server.md): `mimirbased`, storage, deployment, identity, sharing.
`crates/vault-store/` is the vault store on S3-compatible object storage (05 "Storage" and "Vault
store layout"): blobs, the change log, snapshots, the conditional-write probe and GC. The JSON of
its objects is documented in `crates/vault-store/src/model.rs`. A change's `device` (04 "Model")
may be null, for writes that come from no device.

- **R-3.5.1** A vault exists once its `vault.json` (layout format, vault id, created) is written
  with a create-only write; creating it again is refused, and a `vault.json` that names another
  vault or an unknown format is reported as corrupt. A vault id is 1–64 characters of `A-Z a-z 0-9
  _ -`.
- **R-3.5.2** A blob is stored under the SHA-256 of its content (64 lowercase hex digits). The store
  checks the hash when a blob is stored and when it is read, and refuses content that does not
  match. Storing a blob that exists already succeeds.
- **R-3.5.3** Revision `R` exists once `log/<R>.json`, holding that one change, is created with a
  create-only conditional write (`If-None-Match: *`). Of several writers creating the same
  revision exactly one succeeds; the others get a conflict and their change is not in the log.
- **R-3.5.4** A change is committed only if it is well formed (revision ≥ 1, parent = revision − 1, at least one op), every blob its puts write is in the store,
  and its parent revision exists (for revision 1: the vault exists). Otherwise nothing is written,
  and the missing blobs are named. So the log has no gaps, and blobs uploaded without their log
  object (a crash between the two) are no revision.
- **R-3.5.5** Revisions are 12 zero-padded digits in keys, so key order is numeric order. The head
  and the changes after a revision are read by listing the log with `start-after`; a key in `log/`
  or `snapshots/` that is not `<12 digits>.json`, or a gap, is reported as corrupt.
- **R-3.5.6** The manifest at a revision is the latest snapshot at or before it with the later
  changes replayed, and equals replaying the log from revision 0. Replay checks each op's base hash
  (a put's is "absent" for a new file; a rename's target must be absent); a change that does not
  apply is reported as corrupt.
- **R-3.5.7** A snapshot `snapshots/<R>.json` (the full manifest, the change's timestamp, and the
  client change ids of the changes up to R within the last 1000 revisions, R-3.9.13) is written
  with a create-only write. Writing it again finds one with the same manifest and timestamp and
  succeeds; a different snapshot at that revision is reported as corrupt. The ids are derived and
  optional (a snapshot without them is valid); ids that don't fit their snapshot are corrupt
  (decision 2026-11-26-mimirbased-snapshots-carry-the-client-change-ids-of-the-retry-wi).
- **R-3.5.8** Connecting to a store runs the conditional-write probe: a fresh key under
  `<prefix>/.probe/` is written twice create-only, and the second write must be refused (then the
  key is removed). A store that accepts it, or has no create-only writes, is refused with a typed
  error, and nothing else runs against it.
- **R-3.5.9** GC keeps every blob of the manifest at the last revision before the retention window
  and every blob put by a change inside it; once one change is inside the window, all later ones
  are. It moves unreachable blobs older than a grace period to `trash/` instead of deleting them; a
  later run moves trashed blobs that are reachable again back, and deletes the trashed ones still
  unreachable after the grace period. Reads fall back to the trash, so a commit that reused an old
  blob while GC ran loses nothing. `trash/` adds to 05's layout.
- **R-3.5.10** One GC runs per vault at a time, under a lease: numbered objects `gc/lease/<N>.json`
  created create-only. A lease is taken by creating the next number, only once the current one is
  released or expired; its holder stops (lease lost) when it expires or a later number exists.
- **R-3.5.11** Committing a change at a revision that already holds exactly that change succeeds
  (a retry of a write whose response was lost) and is not a conflict.
- **R-3.5.12** The store refuses a plain `http://` endpoint unless `allow_http` is set. Credentials
  never appear in debug output, errors or logs. Requests are path-style unless configured otherwise.

### 3.6 UX
[docs/spec/06-ux.md](spec/06-ux.md): information architecture, capture, task and note views, projects,
sharing, the change feed, conflicts, platform specifics. Built so far: the app in `app/src` (one
React app for desktop, mobile and web: shell, task views, capture, editor, Changes, conflicts,
settings) and the desktop shell in `app/src-tauri`. The core API behind it is a draft until the Rust
side lands (`app/src/core/types.ts` marks each shape CONFIRMED or TODO).

- **R-3.6.1** The sidebar has two tabs at its top, Tasks and Notes (the ARIA tabs pattern: the
  arrows, Home and End move between them). Tasks lists, in order: Capture, Inbox, Today, Upcoming,
  Views, Projects; Capture opens quick capture, the others are places, each with its own address.
  Beside Projects is its "+" ("New project", R-3.6.43) and below it the projects (links to their
  pages). Notes has a filter field, "Recent" (the last 5 notes opened on this device that still
  exist, newest first, by title, narrowed by the filter too), then the notes tree of each open vault
  (R-3.6.41) under a "Notes" heading (the vault's name when several are open) with its "+". Changes
  and Settings, and the sync, conflict and unavailable-vault indicators, stay below both tabs. The
  tab shown is remembered on the device; going to a note or the Notes place shows Notes, going to
  Inbox, Today, Upcoming, Views or a project shows Tasks, and Changes, conflicts and Settings keep
  the tab; at start an address naming a place decides, else the remembered tab. Every "make a new
  one" action is the same "+" control beside its heading, a bordered button with a tooltip and
  the action's name, never a row of the list below it. The Notes place itself lists nothing: it
  points to the tree (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md, docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).
- **R-3.6.2** The app opens on Today, and an unknown address shows Today.
- **R-3.6.3** Shortcuts: `Mod-K` opens the command palette (in a note's text it makes a link, R-3.6.50; confirmed by the product owner, 2026-11-27, docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md), which lists every place and action
  (the places and Settings, the sidebar's two tabs with their shortcuts; quick capture, open folder, the three themes) and filters by words, ignoring case and accents;
  `q` opens quick capture; `Mod-1` and `Mod-2` show the sidebar's Tasks and Notes tabs, also from a
  field, matched by physical key where the digit needs Shift (French AZERTY); web browsers keep
  `Ctrl-1`/`Ctrl-2` for their own tabs (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md). `Mod` is Cmd on Apple platforms and Ctrl elsewhere; the other platform's
  modifier, Alt or Shift held means no match. Single-key shortcuts don't fire while typing in a field.
  A letter shortcut also matches by physical key on layouts whose letters aren't Latin. Shortcut hints
  name the modifier in the locale's words (`Strg` in de-DE).
- **R-3.6.4** Quick capture saves the typed text to the Inbox of the open vault through the core, or
  to the note or project it names (`>Name`, `#Name`, R-3.7.15; its button then reads "Add task"); the
  core writes the canonical line. With no vault open it asks for one first. On desktop a global hotkey,
  `CommandOrControl+Shift+Space`, raises the window and opens
  quick capture. It is not registered under Wayland (the OS hotkey API there is X11-only) or when
  another app holds it; the app works without it and reports which (`app_info`).
- **R-3.6.5** The UI language is the first of the system's preferred languages that has a catalogue:
  the same region first, then the language's first listed variant (`de-AT` gets de-DE, `en-AU`
  en-US), Norwegian and Nynorsk get nb; otherwise en-US. That is the default, "System"; in Settings
  the user can pick one of the twelve locales instead, each named in its own language (English (US),
  English (UK), Deutsch, Deutsch (Schweiz), Français, Italiano, Español, Nederlands, Svenska, Dansk,
  Norsk bokmål, Suomi; "System" in the UI's language). The choice is remembered on the device, never
  in a vault, and applies at once without a restart: the UI strings, `Intl` formatting (R-3.6.7),
  the page's language and the capture grammar (R-3.7.12). With "System" chosen, a change of the
  system's languages is followed while the app runs. Weeks follow the vault's `week_start`
  (R-3.3.4), not the language
  (docs/decisions/2026-11-27-an-in-app-language-setting-per-device.md).
- **R-3.6.6** Every user-visible string comes from the catalogues (`app/src/i18n/locales`, a lint
  rule rejects literal text in JSX). Each of the twelve catalogues has exactly the source's keys, each
  message is valid ICU with the source's arguments, de-CH has no ß, no sentence is left in English, and
  every key is used.
- **R-3.6.7** Dates and numbers are formatted with `Intl` in the UI's locale. A floating date (no
  time zone) shows the same calendar day in every time zone; an instant shows in the device's zone.
  Every date shown in digits follows the date format setting (R-3.6.25): with "Follow language",
  the locale's own numeric form (`Intl`: `27.11.2026` in de-CH, `11/27/2026` in en-US); with a
  fixed format, that one. A date field shows its date that way (R-3.6.14) and reads a typed date
  in the fixed format's order; with "Follow language" it reads it in the order the UI locale's
  capture grammar reads numeric dates in (R-3.7.12: day-first for every launch locale but en-US),
  asked of the core, so a typed date is the same day in the field and in quick capture (Swedish
  `3/4/2027` is 3 April in both); a full ISO date (`2026-04-03`) is read as ISO in every order
  (product owner, 2026-11-27, "yes on all";
  docs/decisions/2026-11-27-the-date-field-reads-typed-dates-in-the-capture-grammar-s-or.md). With a fixed format the due, start, reminder and completion chips and the timestamps
  (Changes, conflicts, history) show the date in it, keeping the language's weekday and time and
  how it joins them (`Sat, 28.11.2026, 3:00 PM`), with the year also for a date this year
  *(assumed 2026-11-27, not confirmed)*; day headings keep the language's written form (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
- **R-3.6.8** The theme follows the system's light or dark setting unless the user picks light or
  dark (in Settings or the palette); the choice is remembered on the device.
- **R-3.6.9** The sync indicator shows the core's state: on this device only (no server), synced,
  syncing, offline with the number of changes waiting, or error. Only error is styled as a problem.
- **R-3.6.10** Empty states: with no vault open, the main area says what a vault is and, where the
  platform can pick folders (desktop), offers to open one; each place says what would be listed there.
  Errors from the core are shown in the UI's words for their code, never as raw codes or messages.
- **R-3.6.11** Below 768 px wide the sidebar is a drawer behind a menu button, with the same Tasks
  and Notes tabs (R-3.6.1), and quick capture is a round button in thumb reach; no width scrolls
  sideways (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
- **R-3.6.12** The UI reaches vault content only through the core boundary (`app/src/core`, `CoreApi`)
  and has no markdown parser (E12). Only the app's own pages can call the desktop shell's commands.
- **R-3.6.13** A task row shows a checkbox ringed in its priority's colour, the title with links (by
  target, without brackets) and tags as the core marked them, a due chip (the core's `TaskRow.due`
  and `due_time`, the day and time in the device's zone for a time in UTC, as written for a
  floating one, R-3.1.62; `due_value` is the stored value; date and time through
  `Intl`, with the year only when the date is outside the current year; overdue and today
  coloured), for a recurring task a chip with its rule in words ("↻ every Monday", from the core's
  `TaskRow.recurrence` worded by the catalogue and `Intl`, the next instance's date in its tooltip;
  a rule the core can't read keeps the bare ↻ mark), a "cancelled" mark on a cancelled task, the
  project's title or "from <note>", an avatar per assignee, and actions on hover or focus (R-3.6.47)
  (docs/decisions/2026-11-27-dates-outside-the-current-year-show-the-year.md, docs/decisions/2026-11-27-a-recurring-task-s-chip-words-its-rule.md).
- **R-3.6.14** In a focused task list: `j`/`k` (or the arrow keys) move, `x` completes or reopens, `e`
  (or a click on the title) edits the title in place (Enter saves, Escape cancels), `t`/`m` set the due date to today/tomorrow,
  `d` opens a date picker (or clears the date), `1`–`4` set the priority and the same key again clears
  it, Enter (or a click on the row's meta line or its Details action) opens the detail panel, `o` opens the source note at the task's line, `p` moves it to a
  project. Keys with Ctrl, Cmd or Alt are left to the app's shortcuts. A reschedule (`t`, `m`, the
  date picker) changes only the date: a time the task's `@due` has is kept at its local time of day
  (the core's `set_due`, R-3.1.62), and
  Save with the date unchanged writes nothing
  (docs/decisions/2026-11-27-rescheduling-a-task-keeps-its-due-time.md). A list of more than 200 rows
  and headings renders only those in and near view, with the selected row always rendered; the keys
  move over the whole list and scroll the selection into view, and each row gives its position and
  the list's length to assistive technology (docs/decisions/2026-11-27-task-lists-are-virtualised.md).
  Every date the app picks (`d`, the detail panel's due, start and reminder dates, a yearly rule's
  date) is the app's own date picker, never the browser's date input: a text field showing the date
  as R-3.6.7 says, read when it is left or Enter is pressed in the order R-3.6.7 gives (any of `. / -`
  or a space between, a two-digit year in this century, no year this year, a four-digit year first
  as ISO; an emptied field is no date; text that isn't a date says how to write one, with today as
  the example, and saves nothing), and a calendar grid after the WAI-ARIA date-picker dialog
  pattern, inline in the `d` dialog (a picked day or Enter saves at once) and behind a "Choose date"
  button in the detail panel. Grid: the month and year as its announced heading, buttons for the
  previous and next month and year, weekday headers and days named in full through `Intl`, today
  marked, the chosen day selected, weeks starting on the vault's `week_start` (R-3.3.4; Monday while
  the core doesn't send it); arrows move a day or a week, PageUp/PageDown a month (with Shift a
  year), Home/End to the week's first and last day, Enter or Space picks, Escape closes (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
- **R-3.6.15** Completing a task shows a toast for 6 seconds with Undo (the core's undo of that
  change); for a recurring task it names the next instance's date. A refused change is reported in
  words.
- **R-3.6.16** Dragging a task onto another moves it before that task, in that task's note (a `move`
  op; the core rewrites only the lines involved). Only lists that show file order offer it (the
  query has no `sort:` and no `group:` line, such as a project page or the Inbox), so a drop always
  changes what the user sees; sorted or grouped lists (Today, Upcoming, By project) offer no drag
  to reorder (Upcoming's drag reschedules instead, R-3.6.46), and a list shown with "Done" or "All"
  none (R-3.6.45) (docs/decisions/2026-11-27-drag-to-reorder-only-in-task-lists-that-show-file-order.md).
- **R-3.6.17** The task detail panel edits the task in place, each field saving as it changes through
  the core's ops: the title (a click edits it; Enter or leaving saves, Escape cancels; `set_title`),
  due date (`set_due`, keeping a time) and time (`set_due_time`: a time on the device's clock,
  stored in UTC, keeping the date, R-3.1.62), start date, priority (or none, `set_priority`),
  project (the triage picker, `set_project`; it offers no "None" (assumed 2026-11-27, not
  confirmed)), assignees (added with the vault's handles offered,
  removed one by one), repeat (doesn't repeat, every day, every weekday, weekly on chosen days, every
  N days, weeks, months or years, monthly on a day, yearly on a date, optionally counted from
  completion; written as the canonical `@every` value, with the rule in words below) and reminders
  (a date and time each, `@remind`) through `update_task`, and the description (saved when the field
  is left, trailing empty lines dropped; `set_description`). It shows where the task is written (a
  link to that line), subtasks (completable), backlinks and history, and offers "Open note" and
  "Promote to note", which opens the new note. Undo is the Changes feed's. On phones it covers the
  screen (docs/decisions/2026-11-27-tasks-are-added-and-edited-in-place-in-every-task-list.md).
- **R-3.6.18** Quick capture sends each edit of the text to the core's capture parser with the
  capture grammar chosen for the UI's locale (R-3.7.12); the phrases it recognised are highlighted in place and listed as chips (field and words).
  Clicking a chip keeps its words as text: its byte span is sent as ignored, and ignored spans move
  with later edits (a span an edit touches is dropped). After `>` a picker offers notes and projects,
  after `@` the assignees in use, after `#` the vault's projects whose title, key or folder name has
  every word typed (ignoring case and accents), those that start with it first (R-3.7.15); a pick is
  written as `>Name`, `#Name` (quoted when it has spaces) or `@handle`; `\#` opens no picker. The
  preview names the vault the task goes to, whose projects a `#Name` matches; an unknown `#Name`'s
  chip reads "New project: Name", and saving one says the project was made (§Q7 of
  docs/proposals/projects-tasks-notes-ux.md, docs/decisions/2026-11-27-tasks-are-added-and-edited-in-place-in-every-task-list.md). Saving sends the text, the ignored spans and that grammar's locale; the core writes the line.
- **R-3.6.19** The note editor (CodeMirror 6) decorates only from the core's parse: heading lines,
  checkboxes, tokens as chips worded per locale, `@id` hidden, links and tags marked, code and
  frontmatter lines styled, bold, italic, strikethrough and code spans styled with their delimiters
  hidden (R-3.1.63), a wiki link with text (`[[Note|text]]`, R-3.1.23) showing only its text,
  `query` blocks as live task lists. The core's UTF-8 byte spans are
  converted to UTF-16 per text and never split a character. The lines the cursor is on show their
  raw syntax; a Source button shows the raw text everywhere. Clicking a checkbox completes or reopens
  the task through the core; Ctrl/Cmd-click on a link opens the linked note, and on a task link
  (`[[@id]]`) the note the task is written in, at the task's line, as "where it is written" does in
  the detail panel (docs/decisions/2026-11-27-ctrl-click-on-a-task-link-opens-its-note-at-the-task-s-line.md).
- **R-3.6.20** The editor saves 800 ms after typing stops, as a `write_note` against the content
  hash it last read; styling does not wait for the save (R-3.6.49). The editor holds the text with
  LF line breaks and sends it so; the core keeps the note's own CRLF or CR endings on the lines
  kept or edited (R-3.1.4), also when it merges the save onto a newer version, so a save of a CRLF
  note changes only the lines typed in. A failed save keeps the text, says so, and is retried with the next edit. A change
  to the note from elsewhere is merged into the editor as one minimal change, so the cursor stays on
  its text; unsaved edits are saved first.
- **R-3.6.21** Typing `[[` in the editor offers notes and headings from the core's search, and `[[@`
  offers tasks; a choice completes the link.
- **R-3.6.22** Beside the note, a panel lists what links to it (open tasks before done ones), and the
  note's conflict cards show above its text.
- **R-3.6.23** The Changes feed groups the core's history by actor, with entries less than 15 minutes
  apart in one group, headed by the actor, the number of edits and files, and the time. Each change is
  worded per locale from its structured description, with its text diff on demand and Undo (disabled
  once the file has moved past it). Filters: by actor kind (people, agents, devices and other apps,
  as R-3.10.7 maps them) and unreviewed only; the core applies both before it limits the list. The
  feed shows the newest 200 changes and "Show older changes" adds 200 more each time, offered while
  older ones exist. Not built yet: the text diff (the core's history entries carry no diff). Changes
  in review mode carry an "Unreviewed" badge and "Mark as reviewed"; the Changes item in the sidebar
  shows their count
  (docs/decisions/2026-11-27-the-changes-feed-counts-app-and-cli-edits-as-people-filters-.md).
- **R-3.6.24** When conflicts are open, the sidebar shows their count, linking to a page of conflict
  cards: both versions with who and when, and Keep mine, Keep theirs and Keep both, which the core
  resolves.
- **R-3.6.25** Settings lists the mounted vaults (close one; open a folder where the platform can),
  then the language (R-3.6.5), the date format ("Follow language", the default, or one of
  `27.11.2026`, `27/11/2026`, `11/27/2026`, `2026-11-27`, each option showing today's date in it;
  remembered on the device and applied at once, R-3.6.7; quick capture reads numeric dates in its
  order, sent to the core as `date_order`, R-3.7.12; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md), the theme (R-3.6.8), and says that connecting to a sync server comes
  in a later version. It is reachable from
  the sidebar and the palette, with or without a vault.
- **R-3.6.26** A query the core can't parse (a view's or a `query` block's) is reported in the UI's
  words for its error kind (`query.<kind>`); every kind the core defines has a message, and an unknown
  one gets a general message.
- **R-3.6.27** The editor runs in a shadow root, so CodeMirror's styles are constructed stylesheets
  and the page keeps `style-src 'self'`; shortcuts look through the shadow boundary, so typing in the
  editor never triggers single-key shortcuts.
- **R-3.6.28** The desktop app opens the folder named on its command line (`mimirbase-app <folder>`, the
  first argument that isn't an option) before the UI asks for vaults; a folder that can't be opened
  leaves the app on its "no vault" screen. Opening a folder (by
  the command line or the folder dialog) opens the vault it is in: the nearest folder at or above it
  that has a `.mimirbase/`, as the CLI finds its vault (R-3.3.54), so a folder inside a vault never
  becomes a second, nested vault. Only a folder in no vault becomes one (R-3.3.3); one that holds an
  vault is refused with `invalid` instead: an open vault, or any folder with a `.mimirbase/` below it,
  found by a breadth-first walk of at most 8 folder levels and 20,000 entries read that follows no
  symbolic link, doesn't look into `.mimirbase/` and passes over folders it can't read. When the walk
  reaches its bound without finding one, the folder becomes a vault *(assumed 2026-11-27, not
  confirmed)* (docs/decisions/2026-11-27-the-desktop-app-opens-the-enclosing-vault-remembers-its-fold.md,
  docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md).
- **R-3.6.29** The web build runs the core as WASM (3.12), loaded only when a vault opens. It starts
  with no vault; a vault in the browser's own storage is named "Vault" and is opened again by itself
  on the next visit on that device, until it is closed; a picked folder has to be picked again after
  a reload (the browser's permission ends with the page).
- **R-3.6.30** A grouped task list (its query has `group: due` or `group: project`) shows a heading
  above each group, in the core's order. By due date: one "Overdue" heading, in the overdue colour,
  above every task due before today, then "Today", "Tomorrow", each later day with its weekday and
  date through `Intl` (and the year when it is not this year, as in R-3.6.13), and "No due date". By project: the project's title, and "No project". Each
  task row says how its list is grouped (`group`), so the client needs no query parser. Headings are
  not options: the list keys move over tasks only (docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md).
  A list over several vaults ("All vaults") is one list merged in its sort order (due date, then
  priority, for the built-in views), not one vault's tasks after another's. The vaults' views can
  define it differently (each vault's own `views/*.md`), so the first mounted vault whose query
  parses decides the grouping and the sort for every row, whether or not it has matching tasks: the
  headings don't come and go with the data (`merge::task_results`, docs/decisions/2026-11-27-all-vaults-lists-merge-by-the-first-vault-s-view-and-keep-ot.md).
  A view note (a note under `views/` opened from the sidebar) runs over the vault it is stored in,
  as a project page runs over its route's vault; "All vaults" spans the built-in Inbox, Today and
  Upcoming (docs/decisions/2026-11-27-a-view-note-runs-over-the-vault-it-is-stored-in.md).
- **R-3.6.31** In a list over several vaults, a vault whose query doesn't parse (a broken
  `views/Today.md`) is named above the other vaults' tasks with its error, in the words of R-3.6.26
  ("In Team, this query doesn't work: …"); the other vaults' tasks are listed as usual. Only when no
  vault's query parses is the list replaced by the error, as for one vault. A failure of a vault's
  session (not of its query) still fails the whole list (docs/decisions/2026-11-27-all-vaults-lists-merge-by-the-first-vault-s-view-and-keep-ot.md).
- **R-3.6.32** What the app shows and counts for the viewer follows the device's current time zone,
  not the vault's `timezone` (R-3.2.5, R-3.3.4): today, tomorrow and overdue, the day headings, and
  the Changes feed's times, and every time stored in UTC (rows, token chips, reminders); floating
  times are shown as written (R-3.1.62). When
  the device's zone changes while the app runs, the app follows it without a restart: the desktop
  shell asks the OS for its zone whenever a window gets focus and every minute, the web build with
  every refresh (R-3.12.3) and on focus, and either tells the UI (`timeZoneChanged`), which loads its
  lists again (docs/decisions/2026-11-27-new-vaults-are-in-utc-and-the-app-shows-the-device-s-time-zo.md).
- **R-3.6.33** The desktop app remembers the folders it has mounted, per device, in `mounts.json` in
  the app's config folder (never in a vault), in the order they were opened, and opens them again at
  the next start, before the command-line folder (R-3.6.28). Closing a vault forgets it. A remembered
  folder whose `.mimirbase/` can't be seen at start (a drive that isn't plugged in, a share that isn't
  connected, a folder deleted or no longer a vault), or that can't be opened, is never made a vault:
  it stays remembered but not open, listed as unavailable in Settings (its folder name, "Can't be
  reached: <path>", "Try again", "Close") and in the sidebar ("<n> vault(s) can't be reached",
  linking to Settings). "Try again" opens it once its `.mimirbase/` is visible, never initialising it,
  and otherwise says "<path> still can't be reached."; "Close" forgets it, and nothing else does
  (docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md). A
  folder keeps its place in the remembered order while it is unavailable and when it opens again
  (by "Try again" or "Open folder"), so a missed start never changes which vault comes first; only
  a newly opened folder is added, at the end. Opening an unavailable folder with "Open folder"
  opens it as "Try again" would, and it is no longer listed as unavailable. These opens and the command-line folder's run off the main
  thread, so the window shows while they index; the UI's list of vaults answers once they are done (docs/decisions/2026-11-27-the-desktop-app-opens-the-enclosing-vault-remembers-its-fold.md).
- **R-3.6.34** The desktop shell opens, for the webview, only folders it got from the user: the
  folder dialog's answer, the command-line folder and the remembered folders (R-3.6.33). Any other
  path the webview sends is refused with `invalid` before anything is read or written there, so
  script in the webview can't mount or initialise other folders (docs/decisions/2026-11-27-the-desktop-app-opens-the-enclosing-vault-remembers-its-fold.md).
- **R-3.6.35** Internal errors (code `internal`: a bug or a broken invariant) that the UI hits are
  reported, not only shown: every core call that fails with `internal`, and the web build's own
  refreshes, go to the platform's `reportError`. The desktop shell writes them to its log (stderr,
  through `tracing`), at error level, once each, with the operation and the error's text (quoted and
  cut to 2,000 characters). The web build reports nowhere in this version; once it connects to a
  server, it posts them to the server's client-error endpoint, which does not exist yet. Expected
  codes (`notFound`, `conflict`, `invalid`, `io`, `unavailable`) are never reported (docs/decisions/2026-11-27-internal-client-errors-are-reported-through-a-platform-port.md).

- **R-3.6.36** Attachments in the live preview (06 "Attachments"): an embed (`![[…]]`, `![…](…)`)
  whose target has an extension other than `.md` is resolved by the core (`resolveLink`, which
  answers `{ file }` for a vault file that is not a note) and shown, off the cursor's line, by its
  kind: an image (PNG, JPEG, GIF, WebP, SVG, AVIF, BMP, ICO, HEIC/HEIF by extension) as an `<img>` of
  the file's bytes from a `blob:` URL, revoked when the widget goes, its alt text the link text or
  else the file name, at its natural size but at most the editor's width, with no size syntax; a PDF
  as its card (R-3.6.37); anything else, and an image the platform can't decode, as a file card with
  an icon, the name and the size (the locale's number format through `Intl`, in steps of 1,024 with
  the units kB, MB, GB *(assumed 2026-11-27, not confirmed)*). On the cursor's line the embed shows
  as typed. A wiki embed's alt text is its text after `|` (R-3.1.23). A file that appears in the
  vault after the note (written by hand, by an agent or by sync) shows once the core reports it.
  A remote image (`![alt](https://…)`, an external image link, R-3.1.24) is never loaded on its
  own: it shows as a placeholder reading "Image from <host> (not loaded)", a plain link to the
  image (an `http:` or `https:` address only; any other scheme is its text, never a link), and, for
  an `https:` address, a "Load image from <host>" button. A click loads that image and shows it in
  place of the placeholder, with its alt text, until the note is closed (drawn again as the cursor
  passes its line, it stays loaded); the choice is not remembered, so the next opening of the note
  shows the button again *(assumed 2026-11-27, not confirmed)*. On desktop the shell fetches the
  bytes (`fetch_remote_image`: `https` only, every redirect on `https`, at most 5 redirects and 30 s,
  an `image/*` content type, at most 32 MiB) and the image shows from a `blob:` URL, so the desktop
  policy keeps `img-src 'self' data: blob:`; on the web, where a page can't fetch the bytes of most
  image hosts (no CORS headers), the `<img>` of the address goes in only after the click, without a
  referrer, and the web policy allows `https:` images for it (R-3.6.40, src/csp.test.ts). An image
  that can't be loaded reads "Couldn't load the image from <host>" with the button again. An
  `http:` image gets no button. Nothing is ever loaded without the click. (docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md)
  A note embed (`![[Note]]`) stays a link. An embed the core can't resolve reads "<name>
  isn't in this vault" *(assumed 2026-11-27, not confirmed)*. A file card opens the file in the
  system's app on desktop (`core_open_file`, which refuses notes, `.mimirbase/`, paths outside the vault
  and program or script types; a refusal is shown as "Couldn't open <name>" with the reason, and
  nothing else is offered *(assumed 2026-11-27, not confirmed)*) and downloads it on the web. A
  Ctrl/Cmd-click on a plain link to such a file (`[[report.pdf]]`) opens it the same way
  *(assumed 2026-11-27, not confirmed)* (docs/decisions/2026-11-27-attachments-in-the-app-inline-images-pdf-previews-with-pdf-j.md).
- **R-3.6.37** An embedded PDF is a card with its first page (drawn when the card scrolls into
  view), the file name and the page count. A click opens the in-app viewer: every page, scrolled,
  each drawn when it scrolls into view, with "Open in system viewer" on desktop and "Download" on the
  web, and Close. Pages are drawn by pdf.js (`pdfjs-dist`, bundled, its worker and files served by
  the app itself) to a canvas only: no annotation, form, XFA or text layer, so no link, form or script
  in a PDF does anything. A PDF pdf.js can't read says "This PDF can't be shown" (docs/decisions/2026-11-27-attachments-in-the-app-inline-images-pdf-previews-with-pdf-j.md).
- **R-3.6.38** Adding files to a note: paste or drop files into the editor, or "Attach file…" (the
  note's toolbar, and the command palette while a note is open) with the file picker. Each file over
  32 MiB is refused with "<name> is too large to attach. Files can be up to 32 MB." before the core is
  called; the core's own refusal (`invalid`, field `bytes`) gets the same message, and its refusal of
  a file named as a note (`invalid`, field `file_name`, R-3.10.10) says "<name> is a note, so it
  can't be attached." A paste whose clipboard has text (`text/plain`) pastes the text even when it
  carries files too (Word, Excel and browsers add a picture of the copied text); only files and no
  text are attached, and text that is only the pasted files' own names, paths or `file://` URIs, one
  per line (what Finder, Explorer and Linux file managers put next to a copied file), is no text. The others go to
  the core one by one (`addAttachment`: the core names and places them, R-3.1.59), and the links it
  returns are inserted at the cursor (at the drop point for a drop), one per line when there are
  several *(assumed 2026-11-27, not confirmed)*, as an ordinary edit of the note, saved like typing.
  The links always stand on lines of their own: a blank cursor line becomes them; otherwise they go
  on new lines after the cursor's line, which is never split or joined to a link; a cursor in the
  frontmatter puts them after it. The cursor then goes to the blank line after the last link (an
  existing blank line, or a new one), so no link is on the cursor's line and each image shows at
  once (R-3.6.36). This is the fix of the product owner's report that a PNG picked with "Attach
  file…" in the desktop app didn't show: picked right after the note opened, its link went in at
  the start of the title line (`![[attachments/x.png]]# Title`) with the cursor on it, so the raw
  link showed (src/shell/attachments/attach.ts `linkInsertion`; attach.test.ts,
  editor/attachments.test.tsx, e2e attachments.e2e.ts "Attach file… picks a PNG"; docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md).
  A pasted image with no name of its own (no name, or the `image.<ext>` browsers give a pasted
  screenshot) is named "Pasted image <date> <time>.<ext>" in the UI's language, the date and time
  written the locale's way with `Intl` (numeric date, hours and minutes) and made safe for a file
  name: `\ / : * ? " < > |` and control characters become `-` in the date and `.` in the time
  (en-GB: "Pasted image 27-11-2026 14.03.png") *(assumed 2026-11-27, not confirmed)*. A dropped or
  picked file keeps its own name. A file the core can't add is reported as "Couldn't attach <name>"
  with the reason. "Attach file…" is offered once the note has loaded. When the note was closed
  before the core added its files, their links are appended to the end of the note through the core
  (`append_to_note`, one per line) and a toast says so: "“<title>” was closed before the link(s) to
  <names> could go in, so it's/they're at the end of the note now"; the note is read first, since
  `append_to_note` creates a missing note, so a note deleted or renamed meanwhile is not recreated
  and counts as a failed append; only if that append fails does
  it say "<names> is/are in the vault now, but “<title>” was closed before its/their links could go
  in" (docs/decisions/2026-11-27-attachments-in-the-app-inline-images-pdf-previews-with-pdf-j.md,
  docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md).
- **R-3.6.39** The task detail panel lists the task's attachments (`TaskDetail.attachments`: the
  files linked from the task's line and its subtree, R-3.10.12) by name, with the path beside it,
  under "Attachments", only when there are any. A PDF opens in the viewer (R-3.6.37); any other file,
  images included, opens as a file card does *(assumed 2026-11-27, not confirmed)* (docs/decisions/2026-11-27-attachments-in-the-app-inline-images-pdf-previews-with-pdf-j.md).
- **R-3.6.40** Attachments are untrusted content. An SVG is shown only through `<img>` from a
  `blob:` URL, which runs no script and loads nothing; a file's bytes are never inlined into the page.
  The content security policies widen by `blob:` in `img-src` (web build and desktop shell,
  pinned by `app/src/csp.test.ts`), and the web build's by `https:` in `img-src` for a remote image
  the user chose to load (R-3.6.36; its only remote source; the desktop shell's has none, as the
  shell fetches the image); neither allows `unsafe-eval` or `unsafe-inline`. pdf.js runs
  with WebAssembly off (its JavaScript decoders instead, so the desktop policy needs no
  `wasm-unsafe-eval`) and in a release with CVE-2024-4367 fixed (4.2.67 or later); the bundles the
  app loads contain no `eval` or `new Function` (pinned by `app/src/shell/attachments/pdf.test.ts`,
  which also opens a PDF full of scripts and actions and checks that none runs) (docs/decisions/2026-11-27-attachments-in-the-app-inline-images-pdf-previews-with-pdf-j.md).
- **R-3.6.41** The notes tree shows a vault's folders and notes as the core lists them
  (`listFolders`: every folder holding a note and every empty folder, folders first and
  alphabetical, notes by title, a note shown by its title), without `.mimirbase/`, `views/` and the
  attachments folder; the projects folder and its project folders are in it (R-3.10.14). Each project
  folder (a folder that is a project's `ProjectSummary.folder`) carries a small project mark,
  named "Open project “<title>”", which opens the project's page, and its menu offers "Open
  project"; expanded, it shows its notes (`index.md` and the rest) like any folder (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md). A folder's disclosure opens and closes it; the open folders are
  remembered per vault on the device (none open when the device can't keep them). A click on a note
  opens it in the editor, and the open note is marked. A filter field above the tree keeps the notes
  whose title has every typed word (ignoring case and accents), the folders whose name has them (with
  their notes), and the folders above them, open. Keys: up and down move, right opens a folder or
  goes to its first child, left closes it or goes to the parent, Home and End go to the ends, Enter
  opens a note or toggles a folder, F2 renames, Delete deletes, Shift+F10 or the menu key opens the
  row's menu (docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).
  In the sidebar's Notes tab the filter is the tab's one field, over every tree and "Recent" (R-3.6.1).
- **R-3.6.42** Changing notes and folders from the tree: "+" beside the tree's heading (in the
  sidebar) or above it (a project's Notes tab), the same control as R-3.6.1's, makes a new note or
  folder at the top level, and a folder's menu (right-click or "…") makes one in it; a note's and a
  folder's menu offers Rename, Move to… and Delete. Each is one core op through `applyOps`
  (`create_note`, `create_folder`, `rename_note`, `rename_folder`, `move_note`, `delete_note`,
  `delete_folder`): the core makes names portable, rewrites links on a rename or move (R-3.1.49) and
  records every file in history. Rename offers the shown title and renames the file
  (`rename_note_as`); when the note's first `# ` heading is its title, written as plain text, the
  core rewrites that heading to the typed name in the same op, so the tree shows what was typed
  (docs/decisions/2026-11-27-renames-keep-project-keys-and-note-titles-new-projects-write.md). A new note opens in the editor; a new folder is stored with its
  `index.md`, which the tree shows as a note in it, titled with the folder's name *(assumed
  2026-11-27, not confirmed)*, and is shown open. Dragging a note onto a folder, or onto the tree
  outside any folder (the top level), moves it there; Move to… lists every other folder of that tree
  (a folder not into itself). A move shows a toast with Undo; Delete asks first ("Delete “<name>”?",
  saying a folder goes with every note in it and that Undo and Changes can bring it back), then shows
  a toast with Undo. Undo of a change that wrote several files undoes each of the core's changes,
  newest first; when the change moved or renamed the note open in the editor, its unsaved text is
  saved first and the editor follows it back. A refused change says "Couldn’t change “<name>”:
  <reason>" in the UI's words for the core's error (docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).
- **R-3.6.43** "New project" (the "+" beside Projects in the sidebar's Tasks tab, R-3.6.1, and a
  button above the list on the Projects page, never a row of a project list; docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md) asks for a
  name, has the core make the project folder with its `index.md` (`create_project`, R-3.1.36) in the
  vault new things go to, and opens the new project's page. A project page has two tabs: Tasks (its
  task list) and Notes, the notes tree of the project's folder (R-3.6.41, R-3.6.42, starting at that
  folder; "Top level" there is the project folder) (docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).

- **R-3.6.44** Every task list (the Inbox, Today, Upcoming, a project page, your own views, a `query`
  block) has an "Add task" row above it, shown as an "Add task" button until clicked: the capture
  field of R-3.6.18 (chips, `>`, `@` and `#` pickers), saved through the core's `capture` with the
  list's defaults (`CaptureRequest.defaults`: the `TaskQueryResult.defaults` the core gives with the
  list: Today due today, a project its key, your own views the simple fields their query fixes, the
  Inbox and Upcoming none). The row says what the defaults give ("New tasks here: due Sat 28 Nov").
  A grouped list also offers a row under each heading (its "+"): a day in Upcoming (Today, Tomorrow,
  later days) gives that day, a project heading that project, "No due date" and "No project" the
  list's defaults without that field; Overdue and completion days offer none. A date, priority or
  `#Name` typed wins over the defaults (the core's rule). Enter saves and keeps the row open and empty
  for the next task; Escape closes it; the list's keys never act on what is typed there. A list shown
  with "Done" has no row (docs/decisions/2026-11-27-tasks-are-added-and-edited-in-place-in-every-task-list.md).
- **R-3.6.45** Every task list has a segmented control "To do · Done · All" (a radio group: arrow keys
  move and choose), default To do, remembered per list on the device (browser storage; storage that
  refuses means To do). The choice goes to the core with the query (`queryTasks(scope, query,
  status)`: `open`, `done`, `all`), which replaces the query's own status term; when the query names
  another status itself (`status_fixed`) the control is not shown. Done lists done and cancelled
  tasks, cancelled ones greyed with a "cancelled" mark, newest completion first; a list grouped by
  due date is grouped by completion day ("Today", "Yesterday", then the date as in R-3.6.30). Today
  with Done shows what was completed today; Upcoming with Done, completed tasks that had a due date
  (docs/decisions/2026-11-27-a-to-do-done-and-all-toggle-on-every-task-list.md).
- **R-3.6.46** In Upcoming, in To do, a task dragged onto another day's section (its heading or any
  row in it) gets that day as its due date through `set_due`, keeping its time; Today and Tomorrow
  are targets like any day, Overdue is not, "No due date" clears the date, and the task's own day is
  no target. The drop never reorders; a toast names the new day ("Moved to Saturday 28 November", or
  "Due date removed") with Undo; keyboard users keep `t`, `m` and `d` (docs/decisions/2026-11-27-drag-a-task-onto-a-day-in-upcoming-to-reschedule-it.md).
- **R-3.6.47** On hover, on the selected row and on focus (always on touch screens) a task row shows
  actions: due date (the date picker of `d`), priority (a menu of 1–4 and none, the current one
  checked), project (the triage picker of `p`), Details (the detail panel) and "…" with Open in note,
  Promote to note and Delete. Delete removes the task line with its subtree (`delete_task`) through
  history, with an Undo toast. A menu opens on click, moves with the arrow keys, closes on Escape or a
  click elsewhere, and its keys never reach the list. Undo of a write that made several history
  changes (`ApplyResult.changes`) undoes each, newest first (docs/decisions/2026-11-27-tasks-are-added-and-edited-in-place-in-every-task-list.md).
- **R-3.6.48** A fenced code block whose info string's first word is `mermaid`, as the core parses
  it (R-3.1.8, `code_blocks`), shows in the live preview, off the cursor's lines, as the drawn
  diagram; with the cursor on one of its lines, or after a click on the diagram, its code shows for
  editing in place, highlighted (keywords, arrows, strings, brackets, comments). A diagram that
  can't be drawn shows its code and, under it, "This diagram can't be drawn:" with the library's
  message; never a blank block. The diagram follows the app's theme and is drawn again when it
  changes. Mermaid (exact pin, MIT) is loaded only when a note shows a diagram; it draws with
  `securityLevel: "strict"`, SVG labels only (no HTML labels), the classic `dagre` layout, and a
  diagram's own `%%{init}%%` or frontmatter can't change the security level, labels or theme. The
  SVG is shown as an `<img>` from a `blob:` URL (revoked when the block goes), so nothing in it runs
  (no script, no links, no click callbacks) and the content security policies stay as they are
  (`style-src 'self'`, no `unsafe-inline` or `unsafe-eval`; src/csp.test.ts). Text is measured in the
  page, hidden, in the font the image draws it in, and drawing meets no refusal of that policy (no
  console error): while a diagram draws, the inline styles Mermaid sets in the hidden element are
  applied through the CSSOM, its `<style>` rules through a constructed stylesheet (as R-3.6.27),
  and the markup it serialises and sanitises carries no inline style; both are written back into
  the SVG's text for the image (shell/editor/diagramStyles.ts; pinned in diagram.test.ts and the
  e2e journey, which fails on a `securitypolicyviolation` event or a console error). Mermaid's optional ELK layout (elkjs, EPL-2.0
  or GPL-3.0, neither on the licence allow list) is not shipped and is turned down: diagrams keep
  the classic layout, and a diagram that asks for ELK shows the error (product owner, 2026-11-27; docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md). Source mode shows the code
  only. LikeC4 is a later step (docs/decisions/2026-11-27-a-formatting-toolbar-styling-on-every-edit-and-lists-that-co.md).
- **R-3.6.49** The editor has the core parse its text on every edit (`parseNote`, the same parse
  `readNote` gives, of the unsaved text), not after the save's pause, so a style shows as soon as its
  markup is complete (bold the moment the closing `**` is typed). One parse runs at a time; edits made
  while it runs are parsed together after it. The parse of a 2,000-line note, with its crossing into
  the UI, fits in one frame (16 ms) in the release WASM build, pinned by a test
  (crates/vault-wasm/js/test/wasm.test.ts) (docs/decisions/2026-11-27-a-formatting-toolbar-styling-on-every-edit-and-lists-that-co.md).
- **R-3.6.50** In the normal view (not in source mode) a formatting toolbar sits above the note's
  text and stays in view while it scrolls: a heading menu (Heading 1, 2, 3, Plain text), Bold,
  Italic, Strikethrough, Code, Link, Bulleted list, Numbered list, Task (`- [ ]`) and Quote. Each is a
  plain text edit in the editor, saved as typing is: an inline style wraps the selection (each line's
  selected text, without the spaces around it; an empty selection gets the pair with the cursor
  inside) or, when the selection is in that style, removes its delimiters; Link makes `[text]()` with
  the cursor where the address goes, or turns a link the selection is in back into its text; a
  heading, list or quote applies to the selected lines (the cursor's line), and a list kind or quote
  every line already has is taken away (a task line is never made a heading). A button shows pressed
  when the core's parse says the format is there: the heading level of the selected lines, the style
  or link the selection is inside, a list kind or quote every selected line has. The toolbar is one
  tab stop with arrow keys, Home and End between its buttons; its labels come from the catalogues and
  each tooltip names the shortcut: Mod+B, Mod+I, Mod+K (link), Mod+Alt+1/2/3 (a heading, or plain
  text when the line already has that level), Mod+Shift+8 (bullets), Mod+Shift+7 (numbers),
  Mod+Shift+9 (task); Mod is Cmd on macOS. In the note's text Mod+K makes a link instead of opening the
  command palette (R-3.6.3) (docs/decisions/2026-11-27-a-formatting-toolbar-styling-on-every-edit-and-lists-that-co.md).
- **R-3.6.51** Enter on a list item continues the list, from the core's parse of the line: `- item`
  gives `- ` (the same bullet character), `1. item` gives `2. ` (the same delimiter) and renumbers the
  items after it in that list while they count on from it, `- [ ] task` and `- [x] done` give
  `- [ ] `; the new line keeps the item's indentation and blockquote markers, and the text after the
  cursor moves to it. Enter on an empty item removes its marker (and checkbox), leaving a plain line,
  which ends the list. Enter pressed before the core has parsed the latest edit puts the line break in
  at once and makes it what it would have been once the parse arrives, keeping what was typed after it.
  Tab moves a list item, with the lines under it, in under the item before it (to that item's text
  column, or one more tab where the note indents with tabs); Shift+Tab moves it out to its parent's
  indentation; where it can't move, the key does nothing, and off a list item Tab moves the focus as
  usual (docs/decisions/2026-11-27-a-formatting-toolbar-styling-on-every-edit-and-lists-that-co.md).

### 3.7 Quick capture
`crates/vault-core/src/capture/` parses what the user types into quick capture (06 "Quick capture")
into a title and task fields; the app, CLI and MCP then write the canonical line.

- **R-3.7.1** The result is the title, the fields as token values in the 01 formats (`@due`
  `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`, `@start` a date, `@remind` a date and time, times local to the
  viewer; on save each time is stored in UTC, `YYYY-MM-DDTHH:MMZ`, in the viewer's zone: "tomorrow
  1pm" in Berlin is `T12:00Z` in winter and `T11:00Z` in summer, R-3.1.62; `@every` rules,
  `@p` 1–4, `@assign` handles) and the target note or project, plus a chip per recognised phrase.
  The title is the input with the chips removed and whitespace collapsed; `[[links]]` stay in it
  (a `#word` names a project, R-3.7.15), and punctuation that followed a removed phrase joins the word before it.
- **R-3.7.2** Conservative matching: false positives are worse than misses, because the user can
  always add a token. A phrase is recognised only when all of it matches: a month word only next to
  a day number ("Call May" is text, "May 5" a date), a prefix ("on", "at", "in", "from") only before
  a phrase. A phrase never runs across punctuation. Text in `[[links]]`, `[link text]`, `` `code` ``
  and tokens typed in the vault syntax (`@due(...)`) is never parsed, nor an unclosed one to the
  end (on save such tokens are tokens, R-3.7.14). Weekday abbreviations that are ordinary words ("wed", "sat", "sun") are not weekdays.
- **R-3.7.3** Relative dates: "today", "tomorrow", "tonight" (today at 19:00); a weekday name is its next instance after today, so on a Wednesday "wednesday"
  is next week's; "next <weekday>" is that weekday in next week
  and "next week" is next week's first day, both by the vault's `week_start`; "in N
  days|weeks|months|years" (N a number or a number word; months clamp to the month's end). A
  relative date is never before today.
- **R-3.7.4** Absolute dates: "28 nov", "nov 28", "28th november 2026", "november 28, 2026",
  `2026-11-28`, and numeric dates in the grammar's order (en-GB `28/11`, en-US `11/28`), with an
  optional four-digit year; without a year a numeric date needs a two-digit part, so fractions like
  `1/2` stay text. With the user's date order (R-3.7.12) the parts follow that order (`dmy`
  `3/4/2027` and `3.4.2027` are 3 April, `mdy` 4 March, `ymd` `2027/4/3` 3 April; without a year
  `ymd` reads month then day) and may be separated by `/`, `.` or `-`, one of them throughout;
  without a year, `.` needs a closing `.` (`3.4.`, which the date takes with it, so `3.4` stays a
  number) and `-` is never a date (`10-12` stays a range). An ISO date (`2026-04-03`) is read as
  such in every order. Without a year a date is its next occurrence on or after today. Invalid
  dates are text. For every date and order, the date written in that order reads back as itself.
- **R-3.7.5** Times: "3pm", "3 pm", "3:30pm", "15:00" (24-hour needs a two-digit hour, so "9:30"
  is text), "noon", "midday", each optionally after "at". A time next to a date (either side) is
  that date's time. A time elsewhere sets the time of a due date that has none. A time with no date
  is today, or tomorrow once that time has passed; but with an `every` phrase and no date it stays
  text, and no first occurrence is computed; likewise with a
  start phrase ("starting monday 9am", "from friday 3pm") and no due date it stays text, so no due
  date before the start is made up.
- **R-3.7.6** Priority: `p1`–`p4` and `!1`–`!4` set `@p`.
- **R-3.7.7** Recurrence: "every day|weekday", "every monday[, friday][ and sunday]", "every
  [N|other] day|week|month|year" (`Nd`/`Nw`/`Nm`/`Ny`, 1 when no number), the format's own `2w`,
  "every month on [the] 1[st]" (`month on 1`), "every year on 12-24|24 dec|dec 24" (`year on 12-24`).
  A `!` right after the rule, or "from completion" / "after completion", adds the `!` suffix.
- **R-3.7.8** "from <date>" and "starting <date>" set `@start`. "remind me <when>" and "remind
  <when>" add an `@remind` (repeatable); a reminder with a day and no time gets the context's default
  time, 09:00, and one with a time and no day is today, or
  tomorrow once it has passed.
- **R-3.7.9** `@handle` adds an assignee, except the format's token keys (`@due`, `@p`, …); in
  capture `@name` is always an assignee, never a flag token.
  `>Name` or `>"Quoted name"` picks the note or project the task is written to.
- **R-3.7.10** A single-valued field (due, start, every, priority, target, project) takes its first phrase;
  later phrases for it stay text.
- **R-3.7.11** Chips: each has its byte span in the input (on character boundaries, never
  overlapping) and the field it set. Turning a chip back into text parses again with its span
  ignored: no phrase may touch an ignored span, so its text stays in the title, and a later phrase
  may then take the field. Turning every chip back, repeatedly, gives the input as the title.
- **R-3.7.12** One parser for every locale; the words are per-locale grammar data
  (docs/decisions/2026-11-25-locale-variants-register-and-capture-parsing.md). en-US and en-GB ship
  at launch and differ only in the numeric date order. Which grammar a locale without one uses is
  the caller's choice. The app chooses it from a table of UI locales (app/src/i18n/locales.ts):
  en-US and en-GB use their own, every other launch locale uses day-first en-GB. A capture preview
  and save take an optional `date_order` (`dmy`, `mdy`, `ymd`; null or absent: the grammar's own),
  the user's date format (R-3.6.25): it replaces the grammar's numeric date order and separators as
  data on the same parser (R-3.7.4); the words stay the locale's. The desktop shell's
  `core_capture_preview` takes it as `dateOrder` and `CaptureRequest` as `date_order`; the web
  build's `capturePreview(text, ignored, locale, dateOrder?)` likewise. MCP's `capture` reads the
  locale's order (product owner, 2026-11-27; docs/decisions/2026-11-27-new-folder-makes-an-empty-folder-numeric-dates-follow-the-da.md).
  A grammar's own order is the core's `session::capture_date_order(locale)` (`invalid` for a
  locale with no grammar; the desktop command `core_capture_date_order`, the web binding
  `captureDateOrder`, `CoreApi.captureDateOrder`): with "Follow language" the app's date field
  reads typed dates in it, so field and capture agree, and the UI keeps no table of orders
  (R-3.6.7; docs/decisions/2026-11-27-the-date-field-reads-typed-dates-in-the-capture-grammar-s-or.md).
- **R-3.7.13** Parsing never fails or panics, whatever the input and the current date; a phrase whose
  date would fall outside the years 0001–9999 is text.
- **R-3.7.14** Text in the vault syntax stays what was typed: on save, tokens typed in the vault
  syntax (`@due(next week)`, the flag `@due`, `@x(1)`; R-3.1.13, R-3.1.14) are tokens on the saved
  line, in their order, before the recognised fields, and the title is the rest. A token typed for a
  single-valued field (`@start`, `@due`, `@every`, `@p`) sets that field, so a phrase for it stays
  text, whichever comes first (assumed 2026-11-27, not confirmed), and a lone time is not placed
  (R-3.7.5). Text the user turned back into plain text (an ignored span) that would read as a token
  is saved escaped (`\@sam`), so it reads back as title text; so is a `#word` the saved line
  would read as a tag (a later `#word`, a `#Name` chip turned back into text: `\#work`), so
  capture never makes a tag (R-3.7.15; docs/decisions/2026-11-27-folder-case-renames-in-two-steps-project-index-notes-keep-th.md); other turned-back text is saved as typed. The
  preview's title keeps the input's text (R-3.7.1, R-3.7.11).
- **R-3.7.15** `#Name` or `#"Quoted name"` (whitespace inside collapsed) names the task's project
  and is a chip (field `project`); the name is the word after `#` without trailing punctuation and
  starts with a letter or digit (a digit too, as `>Name` takes it, so `#2027` names a project
  *(assumed 2026-11-27, not confirmed)*), so `C#`, a lone `#`, `#-x`, an escaped `\#x` and `#` inside links
  or code stay text (an escaped `\#x` is saved as typed and is no tag). Only the first `#Name`
  names the project; a later `#word`, and a `#Name` chip turned back into text, stay title text and
  are saved escaped (`\#work`, R-3.7.14), so they are no tags. Tags are therefore not
  typed in capture: they are added in the detail panel or the editor, and `#tag` in note text stays
  a tag (R-3.1.21). The preview says whether a project of that name exists (its title, folder name
  or key, ignoring case and accents) and gives its key; a new name is created on save (R-3.3.58,
  R-3.10.8). Also `>Name` finds a project by title, folder name or key that way
  (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).

### 3.8 Accounts and access
`crates/mimirbased/` holds the account database (SQLite or Postgres: users, vaults, memberships, device
and agent tokens, invites; 05 "Storage") and the account API; its routes and their JSON are listed
in `crates/mimirbased/src/http/mod.rs`. The roles are section 2. Only local passwords exist so far;
OIDC (05 "Identity and auth") comes later.

- **R-3.8.1** An email address is trimmed, put in Unicode NFC and lowercased once, when it enters
  the server; one account per normalised address. It has one `@`, a non-empty local part of at
  most 64 bytes, a domain of non-empty dot-separated labels, no whitespace or control characters,
  and at most 254 bytes. Addresses are not verified.
- **R-3.8.2** The first account on a fresh server can always sign up. After it, sign-up is closed
  unless the operator sets `[signup] mode = "open"`. Of several
  simultaneous first sign-ups exactly one succeeds.
- **R-3.8.3** A new local password has at least 12 characters and at most 1024 bytes. It is stored only as an Argon2id hash and never logged.
- **R-3.8.4** Login with email and password issues a device token for a named device. A wrong
  password, an unknown address and a malformed one get the same answer (`invalid_credentials`),
  and an unknown address costs the same hashing work.
- **R-3.8.5** A token is 256 random bits as 64 lowercase hex characters behind a prefix that names
  its kind: `vlt_dev_` (device), `vlt_agt_` (agent), `vlt_inv_` (invite). It is shown once, when it
  is created; the server stores only its SHA-256 hash and compares hashes in constant time.
- **R-3.8.6** Device tokens do not expire. A user lists their
  devices and revokes any of them; logout revokes the token used. A revoked device or agent token
  is rejected like an unknown one. Agent and invite tokens are refused on the account API
  (`user_token_required`).
- **R-3.8.7** An agent token has a name (1–64 of `A-Z a-z 0-9 . - _`, unique among its creator's
  active tokens), a role (viewer or editor) and a scope of 1–50 vaults. Its creator needs R-2.4's
  permission in every vault of the scope, or nothing is created. A vault's token list shows only
  that vault of each token's scope. Revoking a token ends it in every vault of its scope; an owner
  of any vault in the scope may do it.
- **R-3.8.8** An owner invites an email address as editor or viewer; owners are made by a role
  change. An invite is valid for 7 days, or 1–30 days as chosen, and can be revoked. A vault has at most one open invite per
  address; an expired one no longer counts. The inviter receives the invite token once and passes
  it on; the server sends no email yet. Only a user signed in
  with the invited address can accept it: an expired invite answers `invite_expired`; a used,
  revoked or unknown one `invite_not_found`; a member `already_member`. When an owner is demoted
  or removed, their open invites to that vault are revoked in the same step, so an invite never
  outlives its creator's right to make it (as R-2.6 does for agent tokens;
  docs/decisions/2026-11-27-invites-end-with-their-creator-s-ownership.md).
- **R-3.8.9** A handle is 1–32 of `a-z 0-9 - _`, starts with a letter or digit, and is unique in its
  vault. The default is the email's local part reduced to those characters (`.` and `+` become `-`),
  with `-2`, `-3`, … when taken; a handle chosen when accepting an invite must be valid and free.
- **R-3.8.10** Rate limits, per process, as token buckets: login per client address and per email
  (burst 10, then 5 a minute), sign-up per client address (5, then 2 a minute), creating agent
  tokens and invites per user (20, then 10 a minute), OAuth token requests (code exchanges and
  refreshes, `oauth_token`) per client address (60, then 30 a minute) and OAuth client
  registrations (`oauth_register`) per client address (20, then 10 a minute), each its own bucket,
  so refreshes are tuned without loosening login; all configurable under `[limits]`
  (docs/decisions/2026-11-27-oauth-has-its-own-rate-limits.md). Over the limit the answer is 429
  `rate_limited` with `Retry-After` (on the OAuth endpoints, OAuth's `temporarily_unavailable`
  with `Retry-After`). The client address is the peer's, or the last `X-Forwarded-For` entry
  when `[proxy] trust_forwarded_for` is set.
- **R-3.8.11** Errors are `application/problem+json` with `type`, `title`, `status`, a stable
  `code`, an optional `field` and `detail`, and the request's `trace_id`, which is also in the
  `x-trace-id` header of every response. The trace id comes from a valid `traceparent` header, or is
  new. A server error (500 `internal`) shows no internals.
- **R-3.8.12** Deleting a vault removes it for all its members, invites and agent tokens at once.
  Its account record is kept, marked deleted, until the vault store's data is purged; when that happens is still
  open (assumed 2026-11-25, not confirmed).
- **R-3.8.13** Every database function on vault-scoped data takes a grant from `authz` and scopes
  every query by the grant's vault id as well as the row's own id, so ids of another vault's rows
  match nothing.
- **R-3.8.14** With `[telemetry] otlp_endpoint` set (off by default), `mimirbased` exports traces and
  metrics over OTLP/HTTP (protobuf) to `<endpoint>/v1/traces` and `<endpoint>/v1/metrics`, and
  flushes them on shutdown. Each request is a server span named `<method> <route template>`, a
  child of the caller's `traceparent` when there is one, so the trace id is the same in the caller,
  the logs, the error body and the trace backend. Each request is recorded in the histogram
  `http.server.request.duration` (seconds; its count is the request count) by route template,
  method and status class (`2xx` …). Ids, paths and personal data are never attributes or labels.
- **R-3.8.15** A vault belongs to one account, its account owner (05 "Deployment"): its creator,
  until a transfer. The account owner is always an owner of the vault: demoting or removing them
  is refused with 409 `account_owner` (after R-2.8's `last_owner` check) until `POST
  /vaults/{id}/transfer` `{user_id}` moves the account to another owner of the vault; a member who
  is not an owner is refused with 422 `validation_failed` on `user_id`, anyone else with 404. Only
  the account owner may transfer (assumed 2026-11-27, not confirmed). Vaults show their
  `account_owner_id` (docs/decisions/2026-11-27-the-account-owner-stays-until-a-transfer.md).

### 3.9 Sync API
`mimirbased`'s sync API on the vault store (`crates/mimirbased/src/sync.rs`, routes in
`crates/mimirbased/src/http/mod.rs`; protocol in [04](spec/04-sync.md) "Protocol", layout in 3.5). Callers
use a device token or an agent token.

- **R-3.9.1** `mimirbased` connects to the vault store at start and refuses to start when the store is
  unreachable or fails the conditional-write probe (R-3.5.8). A new vault is created in the store
  (`vault.json`) before its account record, so a store failure (503 `store_unavailable`) leaves no
  vault behind.
- **R-3.9.2** Blobs are per vault: `PUT /vaults/{id}/blobs/{hash}` stores content whose SHA-256 is
  `hash` (otherwise 422 `blob_hash_mismatch`), is idempotent, and takes at most `[sync]
  max_blob_bytes` (32 MiB by default; 413 `payload_too_large`). `POST /vaults/{id}/blobs/missing`
  names which of up to 1000 hashes still need uploading. `GET /vaults/{id}/blobs/{hash}` streams the
  content through `mimirbased` (no presigned URLs).
- **R-3.9.3** `POST /vaults/{id}/changes` `{ops}` (1 to 1000 put, delete and rename ops, each with its
  base hash; an empty or a longer list is refused with 422 `validation_failed` on `ops`) is committed only if every op's base hash matches the head (per-file compare-and-swap);
  otherwise nothing is committed and 409 `cas_conflict` lists each conflicting path with the
  expected and the found hash. A change that writes a blob not uploaded to this vault is refused
  with 422 `blobs_missing` and the missing hashes.
- **R-3.9.4** A change is committed as revision head + 1 by creating its log object with a
  create-only write, and acknowledged (201 `{rev}`) only after that write. If another writer took
  that revision, the server re-reads the head and checks the ops again; a push is refused only
  against the store's real head, never a stale cache. Pushes to one vault are serialised within a
  process; several processes on one store leave a gap-free log in which every acknowledged change
  is present.
- **R-3.9.5** Every path a change creates (a new file, a rename target) follows the vault-format
  path rules, is already in Unicode NFC, and does not differ only in letter case from another file
  (R-3.1.1 to R-3.1.3), is not under `.mimirbase/local/`, and is neither a file where another file
  needs a folder nor inside a path that is a file; otherwise 422 `invalid_path` names it.
- **R-3.9.6** A snapshot is written at every revision divisible by `[sync] snapshot_every` (100). A
  failed snapshot is logged and does not fail the push.
- **R-3.9.7** `GET /vaults/{id}/events` is a server-sent event stream: `head` with the current head
  when it opens, then `rev` for each revision committed in the vault (`resync` if some were
  missed). With a Postgres account database, replicas relay their revisions to each other through
  `LISTEN`/`NOTIFY`, so a stream on any replica hears every commit; with SQLite one process serves.
  At least every `[sync] events_recheck_secs` (60) a stream checks its caller's access again (the
  first check at a random point in the second half of the interval, so streams opened together
  don't check together; token still
  active, R-2.6 and R-2.7 still allowing a read) and ends once it is gone: a member removed, a
  device logged out or revoked, an agent token revoked, expired or out of scope
  (docs/decisions/2026-11-27-event-streams-end-once-access-is-lost.md). Streams end when the
  server shuts down.
- **R-3.9.8** Viewers (and viewer agent tokens) read: head, manifest, changes, blobs, events.
  Editors (and editor agent tokens, within R-2.6) also upload blobs and push. A change made with a
  device token is recorded as `user:<user id>` with the device token's id as its device; one made
  with an agent token as `agent:<token name>` with no device.
- **R-3.9.9** A background job runs blob GC (R-3.5.9) on every vault under the store's lease,
  every `[gc] interval_secs` (a day), keeping every change's blobs for `retention_days` (30, per
  docs/decisions/2026-11-25-merge-winner-rules-and-history-retention.md) and never trashing blobs
  younger than `grace_hours` (24). A vault whose lease another process holds is skipped. Each
  pass starts at a random vault; a store failure in one vault does not stop it, three vaults in
  a row failing on the store do, and store failures are logged once per pass (E9).
- **R-3.9.10** `GET /vaults/{id}/changes?since=&limit=` returns up to `limit` (default 100, at most
  1000) changes after `since`, in order, and the head; `GET /vaults/{id}/head` the head revision;
  `GET /vaults/{id}/manifest?rev=` the files at `rev` (default the head).
- **R-3.9.11** `mimirbased verify <vault>` checks that every blob GC keeps (R-3.9.9: the head's files
  and every blob put by a change inside the `[gc] retention_days` window) exists and matches its
  hash, that the log has no gaps, and that it replays; blobs GC was allowed to remove are not
  checked. It prints a JSON report and exits 1 when there is a problem (decision
  2026-11-27-mimirbased-verify-checks-the-blobs-gc-keeps).
- **R-3.9.12** Blobs, changes and events reach only the vault in the path: a hash or a revision from
  another vault matches nothing there.
- **R-3.9.13** A push may carry a `client_change_id` (1 to 128 of `A-Z a-z 0-9 . _ : -`), which the
  client keeps across retries of that push and which is recorded in the committed change. A push
  whose id belongs to one of the vault's last 1000 changes, with the same actor and ops, is not
  applied again: it answers 200 with the original revision and `replayed: true`, on any replica.
  The same id with other ops is refused (422).

### 3.10 Session
`crates/vault-core/src/session/` is one open vault as every client uses it: the desktop and mobile
shells, the web client (3.12), the CLI and MCP (3.3), with one set of request and response shapes
(E2). It reads and writes through the vault (3.3.1) on any storage, keeps the notes and the index
(3.2.1) current, and writes as the actor each call names.

- **R-3.10.1** Opening reads and indexes every note. A client reports files changed on its storage
  (`file_changed`, from a watcher, after it recorded them in history); a file whose hash is unchanged
  is not parsed again, a missing file is dropped. `external_changes` first records such files in
  history as the given actor (normally `external`). `reload` re-reads everything. `refresh` (what a
  long-running server does before each request, R-3.3.44) skips a file whose stamp is settled and
  unchanged since it was read: its size, modification time and, where the platform has them,
  status-change time and file identity, settled once the later of the two times is 2 s old.
  A reported change (`file_changed`) and the retry of a write are always read.
- **R-3.10.2** Requests and results have one serde shape each (`session::api`), used by every client;
  field names and enum spellings follow `app/src/core/types.ts`, and types the core already
  serialises (`ParsedNote`, `ChangeRecord`, actors, ids, paths, dates, spans, query errors, capture
  results) appear as they are. Dates are `YYYY-MM-DD`, read by the format's date parser (R-3.1.17):
  other forms (`20261128`, `+002026-11-28`, a date with a time) are refused as invalid.
- **R-3.10.3** Errors carry a language-neutral code, `notFound`, `conflict`, `invalid`, `io`,
  `unavailable` or `internal`, an English message for logs, and, when the error is about one
  request field, that `field` (left out otherwise); the web client passes them as
  `{ code, message, field? }` objects. A changed note is `conflict`; an operation's refusal is `invalid` or
  `notFound`; a storage failure is `io`.
- **R-3.10.4** Every write is the calling actor's. An operation that changes one note runs again
  under the vault's write lock on that note's current text, so other writers never make it fail;
  one that changes several writes each by compare-and-swap, new notes first, then edits, then edits
  that remove text, and runs again (up to 3 times) when the first note changed underneath; a note
  changing after some were written stops it with the written notes named (`conflict`). With an
  expected rev, a note with another rev is refused with its current rev and content. A list of ops
  is applied in order, each on the notes as the previous one left them; an error stops the rest.
  Moving a task before another task puts it, with its subtree, at that task's line and
  indentation, in that task's note (R-3.6.16).
- **R-3.10.5** Lists: the Inbox per R-3.2.26; Today and Upcoming are the first `query` block of
  `views/Today.md` and `views/Upcoming.md`, or the defaults `mimirbase init` writes when the note is
  missing; a project's list is `project:<key>` (sub-projects included); any query text. A project's
  open-task count uses the same query. `[[` search offers notes (by title and text), headings
  (`Note#Heading`) and only tasks with an `@id` (`@t-…`), since only those can be linked. A backlink names the linking note, its line, that line's
  text and the task it is in. A task row's title marks are its links and tags as byte spans of the
  title (the parser's spans mapped through the pieces the title joins, R-3.1.15), in order.
- **R-3.10.6** A whole-note write names the rev it was made from (none: create only, refused when
  the note exists). In strict mode (MCP, the CLI) another rev is refused with the current rev and
  content; in merge mode (the app's editor) the edit is merged onto the current text with the
  3-way merge (3.4), using the expected version from history, and the result names the conflict
  callouts it wrote; a note removed meanwhile is written again; an expected version missing from
  history is a `conflict` (E13). Find/replace edits need each text to occur exactly once; edits
  computed from the current text run under the write lock; appends add text at the end or under a
  heading.
- **R-3.10.7** The Changes feed is newest first, filtered by time (at or after), actor kind, note
  and review state (unreviewed only), and limited in number after the filters. The actor kinds are
  people (`user:` actors, and `app` and `cli`, which a person drives), agents, devices and other
  apps (`external`: edits the watcher saw from outside); the core's own `system` changes are listed
  only unfiltered (assumed 2026-11-27, not confirmed). A change is undoable directly while
  its note still has the change's after-version. Undo restores the before-version as a new change
  by the caller; when the note moved on, the change is reverted on top of it with the 3-way merge,
  but only when that merges cleanly (no conflict callout, no lines kept from both sides, no edited
  text kept against a deletion); otherwise nothing is written (`conflict`).
- **R-3.10.8** A capture is parsed again on save (with the chips turned back into text ignored) and
  written as a task (title and tokens as in R-3.7.14, so a capture whose text holds tokens saves).
  It may carry the defaults of the list it was added in (`due`, `project` by key, `tag`,
  `priority`, R-3.6.36): the due date and priority fill a field nothing typed sets, the tag is
  added at the end of the title unless it is there (a typed `#tag` that is the list's tag, which
  capture would save as text, R-3.7.14, is that tag where it was typed), and the project is used when neither `#Name`
  nor `>Name` was typed; an unknown default project is `notFound`, a bad tag or priority
  `invalid`. The task goes to the project named with `#Name` (R-3.7.15; a new one is created
  first, and the result names its key as `created_project`), else to the project or note named
  with `>Name` (a project by title, folder name or key; an unknown name is `notFound`), else to
  the default project, else to the inbox; with both `>Name` and `#Name` it goes to the `>` note
  with a `@project` token for the `#` project (assumed 2026-11-27, not confirmed); a `>Name`
  naming the project the `#Name` creates (its title, folder name or key, as it will have them)
  is that project, not `notFound`. A refused capture creates no project. A project task
  goes into the project's `index.md` (R-3.1.43). The result lists every history change it made,
  in order (`changes`).
- **R-3.10.9** Replaying note changes that may not have reached the storage (each a note's text
  before and after) as the caller: a note that already has the intended text is left alone; one
  that still has the text before gets the intended text; one changed since gets the change merged
  onto it with the 3-way merge, or the intended text again when it was removed meanwhile; an
  intended removal of a note changed since is not replayed, so the edit stays (E13). Replaying twice
  changes nothing more.
- **R-3.10.10** `add_attachment(note, file_name, bytes)` writes the file into the attachments folder
  as the caller, named and reused by R-3.1.59, and returns its `path` and `link` (`![[<path>]]`).
  It does not change the note: the caller inserts the link through its own write (the editor's
  buffer; the CLI and MCP append it). `note` must be a note path (`invalid`). A file whose name (as
  given, or as made portable) ends in `.md` in any letter case is refused with `invalid`, field
  `file_name`, before anything is written: an attachment is never a note (R-3.1.59), and notes are
  added as notes (docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md). More than 32 MiB
  (33,554,432 bytes; the sync server's default per-file limit, so a file taken in always syncs) is
  `invalid` with `field` `bytes` and a message naming the limit, before anything is written.
- **R-3.10.11** `read_file(path)` returns the bytes of a vault file that is not a note (`invalid`
  for a note or a path under `.mimirbase/`, `notFound` when missing). `list_attachments(note?)` lists the
  files that are not notes, outside `.mimirbase/`, in path order, each with its `size` in bytes and
  `linkedFrom`: the notes with a link resolving to it (R-3.1.59), in path order; with `note`, only
  the files that note links to (`notFound` for a note the vault lacks). `resolve_link` answers
  `{ file: path }` for a link that resolves to such a file. A file written or removed outside the
  app is taken in when reported (`file_changed`) or on `reload`.
- **R-3.10.12** A task's detail lists in `attachments` the files that are not notes linked from its
  line and its subtree (description and subtasks), resolved, in order of appearance, each once.
- **R-3.10.13** The desktop shell's bridge carries attachments as raw bytes: `core_add_attachment`
  takes the file as the request body and the vault, note and file name percent-encoded in the
  `x-vault`, `x-note` and `x-file-name` headers; `core_read_file` answers with the bytes
  (`ArrayBuffer`). `core_open_file(vault, path)` opens a file in the system's app only when it is a
  file of that vault that is not a note, not under `.mimirbase/`, reached through no symbolic link
  (R-3.3.1), and not a program or script (`exe`, `bat`, `cmd`, `sh`, `js`, `desktop`, `lnk`,
  `msi`, `ps1`, `chm`, `iso`, … , and on Unix a file with an execute bit unless its extension is a
  known document type such as `pdf`, `csv` or `png`, since every file on an exFAT, FAT or NTFS
  drive or an SMB share has that bit) *(assumed 2026-11-27, not confirmed)*; anything else is `invalid` with
  `field` `path`. The web client's bindings are `addAttachment`, `readFile` (a `Uint8Array`) and
  `listAttachments`; it has no opener (the UI downloads instead) (docs/decisions/2026-11-27-attachments-in-the-core-one-configurable-folder-the-file-s-o.md).
- **R-3.10.14** `list_folders(root?)` lists the notes tree: every folder holding a note at any
  depth and every empty folder (one holding no file at any depth, R-3.10.15), parents before their
  subfolders in path order, the vault's root (`path` `""`, named after the vault) first; each with
  `folders`, its direct subfolders (alphabetical, folded), and `notes`, its direct notes (by folded
  title). Without `root`, the views folder and the attachments folder (R-3.1.59) are left out; the
  projects folder (R-3.1.36) and its project folders are shown with their notes, and the app marks
  project folders by `ProjectSummary.folder` (product owner, 2026-11-27: "Project folders should be
  first class notes in our new notes navigation tab."; docs/decisions/2026-11-27-new-folder-makes-an-empty-folder-numeric-dates-follow-the-da.md). With `root`, only that
  folder and what is under it. A hidden folder (`.mimirbase/`, any segment starting with `.`) is
  `invalid` as `root` and never listed.
- **R-3.10.15** `create_note { folder, name }` writes `<folder>/<stem>.md` holding `# <name>`
  (`""`: the root); the stem is the name made portable as R-3.1.53 makes a promoted note's
  (`#`, `[`, `]` also become `-`; `Untitled` when nothing is left), with ` 2`, ` 3`, … when taken
  (letter case ignored). `create_folder { path }` makes each segment portable the same way and
  makes a real, empty folder, with no file in it (R-3.3.1): the tree shows it (R-3.10.14), and it
  syncs once it holds a file (sync stores files, not empty folders: section 3.4). No file is written, so
  it has no history change and nothing to undo. A folder that exists, holding a file or empty
  (letter case ignored), is `conflict`; storage that keeps files only (the server's store) refuses
  it as `invalid`. `create_note` returns the new note in `created`, `create_folder` the folder
  (product owner, 2026-11-27; docs/decisions/2026-11-27-new-folder-makes-an-empty-folder-numeric-dates-follow-the-da.md). Projects keep their `index.md` (R-3.3.58).
- **R-3.10.16** `rename_note { path, to }` and `move_note { path, folder }` (which keeps the file
  name) rewrite every link to the note, and the note's own relative links when its folder changes,
  as R-3.1.49 does, then rename the file; `rename_folder { from, to }` does this for every note in
  the folder and moves every other file with its links rewritten (R-3.1.59). Before anything moves,
  every project whose generated key (R-3.1.38) the move would change, its own folder renamed or
  another's numbering shifted, gets that key written into its `index.md` (creating it when the
  folder has none), as `lint --fix` does (R-3.1.56), so `@project(key)` tokens keep resolving
  (docs/decisions/2026-11-27-renames-keep-project-keys-and-note-titles-new-projects-write.md). A
  rename or move of a project's `index.md` (R-3.1.36) to a path that is not an `index.md` is
  `invalid`, names the project and changes nothing, since the project would lose its key, title
  and status and its tasks would leave it; renaming or moving its folder renames the project
  (docs/decisions/2026-11-27-folder-case-renames-in-two-steps-project-index-notes-keep-th.md). A target that exists
  is `conflict`, except a spelling of the note or folder itself that differs only in letter case
  (R-3.1.3); a folder moved into itself, or the root, is `invalid`. Where the storage folds case
  (macOS, Windows), a folder keeps its spelling while it holds a file, so a folder renamed only in
  letter case (`Work` to `work`) is renamed in two steps: every file in it moves out to a
  temporary name beside the folder, which empties it, then to its path under the new spelling,
  recorded so that an interrupted rename is put back at open (R-3.3.5); history has one rename
  per file, as on any storage. If the storage still lists a file under the old spelling (something
  the listing leaves out keeps the folder), every file is moved back and the rename is `invalid`
  (docs/decisions/2026-11-27-folder-case-renames-in-two-steps-project-index-notes-keep-th.md). A note moved into another spelling of a folder that holds other files (`Work/a.md`
  to `work/a.md`) is `invalid` and changes nothing, and so is undoing one file's rename of such a
  folder rename while the folder holds others; renaming the folder does it *(assumed 2026-11-27,
  not confirmed)*. `rename_note_as { path,
  name }` and `rename_folder_as { from, name }` take a name as typed (the tree's Rename, R-3.6.42),
  make it portable as `create_note` and `create_folder` do, rename within the same folder, and
  return the new path in `created`; `rename_note_as` also rewrites the note's first `# ` heading to
  the name when that heading is its title (R-3.6.42).
- **R-3.10.17** `delete_note { path }` and `delete_folder { path }` (every file under it) remove
  the files through history as the caller. Links to them are left as written. Every op returns all
  the history changes it made in `changes`, in order; undoing them newest first restores every
  file and link as it was. `delete_folder` also removes the empty folders in it and the folder
  itself, and keeps the folder that held it, empty if nothing else is in it: deleting a folder
  never takes its parent away. `rename_folder` moves the empty folders in it too; the folder it
  leaves follows R-3.3.1, as a moved note's does. Empty folders have no history: undoing a delete
  or rename restores the files, not the empty folders (docs/decisions/2026-11-27-new-folder-makes-an-empty-folder-numeric-dates-follow-the-da.md).
- **R-3.10.18** `query_tasks(query, status?)` takes the list's status choice (`open`, `done`,
  `all`; none: the query as written). The choice replaces a top-level `is:open` (or the implied
  one, R-3.2.4): `open` is `is:open`, `done` is `is:done or is:cancelled` sorted `completed` (a list
  grouped `due` is grouped `done`), `all` is every status. Today with `done` is what was done or
  cancelled today; Upcoming with `done` is the done and cancelled tasks with a due date. When the
  query has any other status term (`is:done`, `is:open` under `or` or `-`, …) the choice is ignored
  and the result says `status_fixed: true`. The merge of several vaults' lists keeps the completion
  order (R-3.6.31; docs/decisions/2026-11-27-a-to-do-done-and-all-toggle-on-every-task-list.md).
- **R-3.10.19** Every task list's result carries `defaults`, the fields a task added to it takes
  (`CaptureRequest.defaults`, R-3.10.8), or null: Today its date as `due`, a project its key, a
  query the simple fields it fixes when unambiguous (one top-level `due:` of a single day, `#tag`,
  `p:` with `=`, `project:` naming an existing project by key, title or folder name, each the only
  term of its kind anywhere in the filter), the Inbox and Upcoming none (proposal
  projects-tasks-notes-ux §Q8(a)).
- **R-3.10.20** A project's list, when its query has no `sort:`, lists the tasks of the project's
  `index.md` first, in file order, then the other notes' in path order. `ProjectSummary` gives the
  project's `folder`, `index` (its `index.md`, null when it does not exist yet) and `path`
  (`<folder>/index.md` either way) (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
- **R-3.10.21** A task row gives `cancelled` (the `@cancelled` date) and `recurrence`: for an
  `@every` rule that reads, its canonical text (`rule`), what it repeats on (`repeat`: `day`,
  `weekday`, `weekdays` with `days` as `mon` … `sun`, `interval` with `n` and `unit` `day` … `year`,
  `month_on` with `day`, `year_on` with `month` and `day`), `from_completion` (`!`) and `next`, the
  due date completing the task today would give the next instance (R-3.1.33); null otherwise, while
  `recurring` still says the task has an `@every`. `set_repeat { task, repeat, from_completion }`
  takes the same parts (`repeat` null removes the rule) and writes the canonical `@every` text, so
  no client writes rule text itself; parts no rule has (an unknown day or unit, `n` of 0, a day out
  of range, no days) are `invalid`. The detail gives the `@remind` values as
  `reminders`. The web client's bindings take the choice as `queryTasks(query, status)` and list
  folders as `listFolders(root)`; the desktop shell's commands are `core_query_tasks` (`status`),
  `core_list_folders` (`vault`, `root`) and `core_capture_preview` (`vault`, the vault a `#Name` is
  looked up in, else the first open one).

### 3.11 Remote MCP: OAuth
`mimirbased` is the OAuth 2.1 authorization server for its MCP endpoint `<public_url>/mcp`, following
the MCP authorization spec (revision 2026-07-28); code in `crates/mimirbased/src/oauth.rs` and
`crates/mimirbased/src/http/oauth.rs`. The page text is in `crates/mimirbased/locales/`.

- **R-3.11.1** Metadata: `/.well-known/oauth-authorization-server` (RFC 8414: issuer = the public
  URL, `code_challenge_methods_supported` `["S256"]`, `authorization_response_iss_parameter_supported`)
  and `/.well-known/oauth-protected-resource` and `…/mcp` (RFC 9728: resource `<public_url>/mcp`,
  this server as its authorization server, scopes `vault.read` and `vault.write`).
- **R-3.11.2** Clients register dynamically (RFC 7591) as public clients (no secret) with 1 to 10
  redirect URIs, each `https://` or `http://` to a loopback address, without a fragment; redirect
  URIs are then matched exactly. Client ID Metadata Documents are not supported yet.
- **R-3.11.3** The authorization code flow requires PKCE with S256. An unknown client or an
  unregistered redirect URI gets an error page and no redirect; every other error, and every
  answer, goes back to the redirect URI with `state` and `iss` (RFC 9207). Codes are single use and
  live 5 minutes; a code used twice revokes the token it gave.
- **R-3.11.4** The user signs in with their password on the authorization page, then picks the
  vaults (those where they may create agent tokens, R-2.4) and the access (read only, or read and
  write when the client asked for `vault.write`). The pages show the client's name and its
  redirect host, warn for loopback redirects, run no scripts and cannot be framed.
- **R-3.11.5** The `resource` parameter (RFC 8707) must name `<public_url>/mcp` in the authorization
  and token requests; the user's right to grant each vault is checked again when the code is
  exchanged.
- **R-3.11.6** The access token is an agent token for the consented vaults and role (so R-2.6 and
  R-3.8.7 apply, and it is listed and revocable with the user's agent tokens); it expires after an
  hour. The refresh token lives 30 days and is replaced on every use; using a replaced refresh
  token revokes the access it belongs to. Once its refresh token has expired the access is ended:
  it is revoked before a code exchange chooses a name for the user's new token and by each GC
  pass, so it leaves the token listings and frees its name (R-3.8.7;
  docs/decisions/2026-11-27-ended-oauth-tokens-are-revoked.md). Agent tokens made by hand are
  accepted as bearer tokens too. Each GC pass deletes the OAuth records that can no longer matter: replaced refresh tokens
  and codes of access that is revoked or past its refresh expiry, codes never exchanged a day
  after they expired, and clients with no token, code or consent 30 days after they registered
  (docs/decisions/2026-11-26-oauth-rows-pruned-by-the-gc-pass.md).
- **R-3.11.7** The sign-in and consent pages are in the first language of the browser's
  `Accept-Language` (by quality) that has a catalogue in `crates/mimirbased/locales/`: the exact tag,
  else the first catalogue of its language (`en`, `en-AU` → en-US; `de`, `de-AT` → de-DE; `no`,
  `nn` → nb), as the app does (R-3.6.5); else en-US. Every catalogue has the same keys and
  placeholders as en-US.
- **R-3.11.8** Browsers on other origins may call the OAuth metadata, registration and token
  endpoints and `/mcp` only from the origins listed in `[cors] allowed_origins` (exact origins;
  none by default; never `*`). Preflight requests are answered; credentials are never allowed; the
  headers MCP clients send are allowed, and `WWW-Authenticate`, `Mcp-Session-Id` and
  `Mcp-Protocol-Version` are exposed.

### 3.12 Web client
`crates/vault-wasm/` runs the session (3.10) in the browser as WASM; `crates/vault-wasm/js/` holds
the storage adapters and a client wrapper
(docs/decisions/2026-11-25-web-client-storage-bridge-in-memory-mirror-flushed-through-j.md).

- **R-3.12.1** A vault lives in a folder the user picked (File System Access API, Chromium-based
  browsers) or in the origin's private file system (OPFS, in a folder per vault), both behind one
  storage interface (list, read, write, append, rename, remove, make, remove and list empty
  folders, lock; R-3.3.1). Opening loads every file, `.mimirbase/local/` included, and the empty
  folders into memory; the session runs on that mirror, and every change is journaled. Making and
  removing an empty folder are written unchecked; the storage leaves a folder that holds anything.
- **R-3.12.2** Flushing writes the journal to the storage in order, under the vault's lock (Web Locks
  across tabs where the browser has them). A note's write, rename or removal is written only if the
  storage still holds what the mirror last saw there; otherwise nothing of it is written, the
  stored version is taken into the mirror and recorded in history as an external change (the tab's
  change stays in history), the note is reported as a conflict, and later changes to it (and to the
  target of a rename that was not written) in the same flush are skipped. Files under
  `.mimirbase/local/` are written unchecked: history's log by appends, blobs by content.
- **R-3.12.3** Refreshing lists the storage, re-reads files whose size or modification time changed
  and takes in those whose content differs (or that are gone): they are recorded as external
  changes and re-indexed, and the changed notes are reported. Empty folders made or removed
  outside the tab are taken in too, reported as `folders_changed` (the client: `foldersChanged`).
  The app refreshes on focus and on a timer.
- **R-3.12.4** The client wrapper runs one call at a time and flushes after every write, also after a
  write that failed part-way, and before a refresh; a write resolves with the flush's conflicts. A
  flush that fails part-way puts the changes it did not write back in the journal.
- **R-3.12.5** Every write the web client makes is by the actor `app`.
- **R-3.12.6** Write-ahead copy (E13, decided by the coordinator 2026-11-25): before a flush starts,
  the client stores every note changed since the last completed flush (its text before and after;
  attachments, which are not text, are not in it, and a replay skips any it finds)
  in IndexedDB with strict durability, and clears it once a flush leaves nothing pending. At the
  next open the client replays what is stored (R-3.10.9), flushes, and clears it. A write resolves
  only after its copy is stored and its flush done, so an acknowledged write is never lost.
- **R-3.12.7** Private browsing is not supported
  (docs/decisions/2026-11-25-private-browsing-is-not-supported-the-web-app-warns-when-it-.md). At
  start the web client checks that the origin's private file system can keep a file (it creates,
  writes and removes a probe file). Where it can't (as in Safari's private windows), the no-vault
  screen warns that private windows aren't supported and asks for a normal window, and offers no
  vault in the browser's storage; a folder the user picks is still offered where the browser can. A
  private window whose browser does keep files there is not detected: its storage ends with the
  window.

### 3.13 Remote MCP: server-side sessions
`mimirbased` serves the MCP tools at `<public_url>/mcp` on the server's copy of each vault (code in
`crates/mimirbased/src/mcp/`; the tools are `crates/vault-mcp`'s, the session 3.10's).

- **R-3.13.1** Callers of `/mcp` present an agent token, made by hand or issued through OAuth
  (R-3.11.6), as `Authorization: Bearer`. Without a valid one the answer is 401 with
  `WWW-Authenticate: Bearer resource_metadata="<public_url>/.well-known/oauth-protected-resource/mcp",
  scope="vault.read vault.write"`, plus `error="invalid_token"` when a token was presented.
- **R-3.13.2** Each (token, vault) pair has a session over the vault's head as stored. Its writes
  are pushes as `agent:<token name>` (R-3.9.8), each file compared with the head (R-3.9.3) and
  re-checked against the store before a write is refused; the token's right to write the vault is
  decided again for every write, so a revoked or demoted token stops writing at once. The
  session's history and caches (`.mimirbase/local/`) stay on the server and are never pushed. They
  live in memory with the vault's copy (R-3.13.6), which keeps at most 32 MiB of the before and
  after versions behind undo and conflict records; past that the oldest are dropped, and undoing a
  change whose versions were dropped answers `unavailable` (undo unavailable), never an internal
  error (docs/decisions/2026-11-27-remote-mcp-undo-history-is-bounded.md).
- **R-3.13.3** Before a session serves a call it catches up with the store, so it sees every
  change made by sync clients and other agents up to that moment. A call opens and catches up
  only the session of the vault it uses (R-3.3.48); the others in the token's scope are checked
  only for being initialised (R-3.13.4: one read of the store's manifest, remembered once a vault
  is), and `list_vaults` reads their settings from the config at the store's head
  (docs/decisions/2026-11-27-mcp-opens-only-the-vault-a-call-uses.md).
- **R-3.13.4** A vault whose files no client has synced yet (no `.mimirbase/config.toml`) is left out
  of the caller's vaults until a client has synced it; a caller with no other vault gets
  `vault_not_initialised`.
- **R-3.13.5** A token reaches only the vaults in its scope it can read (R-2.6, R-2.7); those it may
  not write are read-only for it.
- **R-3.13.6** A session unused for `[mcp] idle_secs` (15 minutes) is closed, at most
  `max_sessions` (256) stay open (the least recently used close first), and a vault's in-memory
  copy goes with its last session; the next call opens them again from the store.
- **R-3.13.7** `/mcp` serves vault-mcp's tools, resources and prompts over streamable HTTP for the
  vaults in the caller's scope (each tool takes the vault's id): a caller with only read-only
  vaults is offered the read tools only and its writes are refused with `read_only`; a vault
  outside the scope is `not_found`. Browser requests are refused unless their origin is allowed
  (R-3.11.8), and the `Host` must be this server's public host or a loopback address.

## 4. Architecture

```
                  ┌───────────── vault-core (Rust) ─────────────┐
                  │ format · index · query · merge · sync · MCP │
                  └──┬──────────┬──────────┬──────────┬─────────┘
        native       │   WASM   │  native  │  native  │
     ┌───────────────┴┐ ┌───────┴──────┐ ┌─┴──────┐ ┌─┴──────────────┐
     │ Tauri 2 shells │ │ web (folder  │ │ vault  │ │ mimirbased (axum)  │
     │ desktop+mobile │ │ or OPFS)     │ │ CLI    │ │ sync, MCP, auth│
     └──────┬─────────┘ └──────┬───────┘ └────────┘ └──┬──────────┬──┘
            └── React UI ──────┘                       │          │
                                              accounts DB      vault store
                                            (SQLite / PG)    (S3-compatible,
                                                             authoritative)
```

- **Layering:** `vault-core` holds the format, merge and query logic as pure functions (no IO), plus
  adapters behind traits for files, the index database and the network. The shells, CLI and server
  only compose the core and do IO. The UI never parses or writes markdown itself; it calls the core.
- **One implementation of the format** (E2): no second parser in TypeScript or anywhere else.
- **Stack and alternatives:** docs/decisions/2026-11-25-stack-rust-core-tauri-2-react-axum-sqlite-or-postgres.md.
- **Data stores:**
  - on a device: the markdown files (the truth for that device's working copy) and a SQLite index
    (derived);
  - on the server: the **vault store** in S3-compatible object storage, the
    authoritative, durable copy of every vault (blobs, change log, snapshots); and an account
    database (SQLite or Postgres) for accounts, access and rebuildable caches
    (docs/decisions/2026-11-25-object-storage-is-the-authoritative-store-for-vault-data-the.md).

## 5. Conventions

- **Files:** UTF-8, LF written (CRLF accepted), portable paths (3.1).
- **Names:** the product is **Mimirbase**, never translated and never shortened to "Mimir"
  (docs/decisions/2026-11-27-the-product-is-named-mimirbase.md): the CLI `mimirbase`, the server
  `mimirbased`, the desktop app `mimirbase-app` (app identifier `app.mimirbase`), a vault's own folder
  `.mimirbase/`, environment variables `MIMIRBASE_*` and `MIMIRBASED_*`, the user config folder
  `$XDG_CONFIG_HOME/mimirbase/`, the MCP server name `mimirbase`. "Vault" stays the word for a workspace.
- **Locales:** en-US, en-GB, de-DE, de-CH, fr, it, es, nl, sv, da, nb, fi
  (docs/decisions/2026-11-25-twelve-launch-locales.md). Dates, times and numbers are formatted with
  `Intl` for the user's locale, never by hand. de-CH: no ß, Swiss formats.
  - Norwegian is Bokmål (nb). French, Italian, Spanish and Dutch use one variant each (fr-FR, it-IT, es-ES, nl-NL).
  - Register: informal address (du, tu, tú, je), as personal productivity apps usually do.
  - Quick-capture date parsing ("tomorrow 3pm") works in English at launch, and other locales are added as per-locale grammar data on the same parser. The UI is fully translated in all twelve.
- **Error shapes:** problem+json from `mimirbased`; MCP tool errors carry a code and, for revision
  conflicts, the current revision and content.

## 6. Quality workflow

The gate (`make check`), the slow suites and the review loop: see CLAUDE.md and /discipline:working.

## 7. Phases

1. **Local core:** vault-core (format, index, query), CLI, stdio MCP, desktop app against a local
   folder.
2. **Sync server:** `mimirbased` with the vault store on S3-compatible storage (authoritative) and SQLite for
   accounts; device and agent tokens; web client; history; change feed
   (docs/proposals/sync-server.md).
3. **Mobile:** iOS and Android shells, quick capture, widgets, local notifications.
4. **Sharing:** members, roles, `@assign`, Today across vaults, Postgres, SaaS deployment.
5. **Later:** direct client-to-store sync without a server (same layout), live co-editing sessions, comments (inline in the files), a read-only ICS calendar feed,
   E2EE vaults, a web clipper (browser extension and agent tools; docs/proposals/web-clipper.md), a calendar view
   of tasks and then two-way calendar sync with Google and Microsoft (docs/proposals/calendar.md).
   Reminders are local notifications in v1.

Out of scope: see the non-goals in section 0.
