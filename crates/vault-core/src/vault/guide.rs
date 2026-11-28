//! The agent guide (R-3.3.3, R-3.3.71 to R-3.3.74): the block Mimirbase keeps in a vault's
//! `AGENTS.md`, its refresh when a newer version opens the vault, and the reference sections
//! the full guide (`mimirbase help agents`, the MCP resource `mimirbase://guide`) adds to it.
//!
//! One source: the block's text ([`GUIDE_BODY`]) is what `init` writes, what a refresh puts
//! back, and the start of the full guide, so the three never drift
//! (docs/decisions/2026-11-27-agents-md-keeps-a-managed-block-and-the-full-guide-is-genera.md).

/// The line that opens the managed block of `AGENTS.md` (R-3.3.71).
pub const GUIDE_START: &str = "<!-- mimirbase:start -->";

/// The line that closes the managed block of `AGENTS.md` (R-3.3.71).
pub const GUIDE_END: &str = "<!-- mimirbase:end -->";

/// The version of the managed block's text. Raise it whenever [`GUIDE_BODY`] changes (a test
/// pins the text's hash to the version), so that a newer app refreshes vaults written by an older
/// one and an older app leaves a newer block alone (R-3.3.72).
pub const GUIDE_VERSION: u32 = 4;

/// The version line written right after [`GUIDE_START`], `<!-- mimirbase:guide-version N -->`.
const VERSION_PREFIX: &str = "<!-- mimirbase:guide-version ";
const VERSION_SUFFIX: &str = " -->";

macro_rules! guide_body {
    () => {
        r#"# Working in this vault

This folder is a Mimirbase vault: a task manager and notebook kept as plain markdown files.
People, the app and agents edit the same files, so follow these conventions. Mimirbase keeps the
text between the `mimirbase:start` and `mimirbase:end` markers up to date; write your own notes
for agents below the end marker, where they are never changed.

## Notes and links

- Every `.md` file is a note. Its title is the first `# Heading`, or the file name.
- Optional YAML frontmatter at the top. Keep `id: n-…` if it is there.
- Link notes with `[[Note title]]`, or `[[Note title|shown text]]` to show other words; a
  heading with `[[Note#Heading]]`, a task with `[[@t-8f2k]]`. Tag with `#tag` (nested:
  `#work/client`).
- Paths must work on every system: no `\ : * ? " < > |`, no trailing dots or spaces, no names
  like `CON` or `NUL`, and no two names that differ only in letter case.
- Write UTF-8 with LF line endings.

## Tasks

A task is a list item with a checkbox:

```markdown
- [ ] Draft copy for [[Landing page]] #writing @status(In progress) @due(2026-11-28) @p(high) @id(t-8f2k)
```

- Status: `[ ]` open, `[x]` done, `[-]` cancelled. An open task can be in between with
  `@status(name)`, a name from `statuses` in the config (by default `In progress`, `Blocked`,
  `Waiting`); completing or cancelling a task removes it.
- Metadata are `@key(value)` tokens at the end of the line, such as `@due(2026-11-28)`,
  `@p(high)` (`high`, `medium` or `low`), `@every(monday)` and `@project(key)`. Unknown tokens
  are kept.
- Dates are `YYYY-MM-DD`. Write times in UTC: `@due(2026-11-28T14:00Z)`.
- Indented checkbox items are subtasks; indented plain lines are the task's description.
- Never remove or change `@id(...)` (or a note's `id:`): the app, links and sync follow a task
  by it. Keep it when you edit, move or reword a line, and never copy it onto a new task. New
  tasks may go without one; the app adds it.
- To complete a recurring task (`@every`), change `[ ]` to `[x]`: the app adds the next
  instance above it, with `@prev(...)` pointing at the done one. Don't add it yourself.

## Projects and where to put things

- A project is a folder, anywhere, whose `index.md` has `type: project` in its frontmatter;
  every note in it belongs to the project. Its `index.md` holds the project's settings and,
  under `## Tasks`, its tasks. `mimirbase project mark <folder>` makes a folder a project.
- A project whose `index.md` says `status: done` or `status: archived` is finished: its open
  tasks drop out of the task lists. `mimirbase project status <project> archived` sets it.
- New tasks without a better home go to the inbox, `Inbox.md` (see `inbox` in the config).
- Daily notes live under `daily/`, saved views (notes with a `query` block) under `views/`.
- Don't edit anything in `.mimirbase/local/`: it is this device's cache and history.

## Files and images

Put images, PDFs and other files in `attachments/` (see `attachments` in the config) and link
them from a note with their full path: `![[attachments/receipt.pdf]]` shows the file in the
note, `[[attachments/receipt.pdf]]` links to it. Keep file names portable, as above.

## Working with people

People and agents share this vault as equals: assign, track and hand over work the same way.

- Assign a task with `@assign(name)`: a person as `@assign(sam)`, an agent as
  `@assign(agent:claude)`. `mimirbase ls "assign:agent:claude is:open"` lists an agent's tasks
  (`assign:me`, `assign:none` work too).
- Every change is recorded with its author and shown in the app's Changes feed, where people can
  review and undo it. When you edit the files directly while `mimirbase watch` runs, start it as
  `mimirbase watch --as agent:<your name>` so your changes carry your name.
- Change a task's state (complete it, reassign it, change its dates or fields) through the
  command line (`mimirbase done <id>`, `mimirbase edit <id> --set assign=…`) or MCP rather than
  by editing the line: they write it whole and keep history right. Editing a task's text,
  description and notes directly is fine.
- Don't take over or rewrite a task assigned to someone else; ask instead.
- To ask a person for a decision, add a task assigned to them next to yours, with the question
  and its context as the task's description and the options as subtasks (`- [ ] Option A`);
  link it from your task (`[[@t-…]]`), and pick your task up again once it is done. Their answer
  is in the subtask they ticked and in its description or a linked note.
- Keep your working notes with the work: as indented description lines under the task, or in a
  note linked from it, so people and other agents can follow what was done and why.

## Working safely

- Prefer the command line (`mimirbase add`, `mimirbase done <id>`, `mimirbase edit <id>`, …)
  or the MCP server (`mimirbase mcp`): they keep ids, recurrence and history right.
- Editing the files directly is fine too: change only the lines you mean to, keep tokens you
  don't know, then run `mimirbase lint` and fix what it reports until it is clean
  (`mimirbase lint --fix` writes the canonical forms).
- `mimirbase help agents` prints the full guide: every token, the query language, the
  commands and the MCP tools.
"#
    };
}

/// The managed block's text, without its markers and version line: what `init` writes, what a
/// refresh puts back, and the start of the full guide (R-3.3.71, R-3.3.73).
pub const GUIDE_BODY: &str = guide_body!();

/// `AGENTS.md` as `init` writes it (R-3.3.3): the managed block alone, version
/// [`GUIDE_VERSION`].
pub const AGENTS_MD: &str = concat!(
    "<!-- mimirbase:start -->\n",
    "<!-- mimirbase:guide-version 4 -->\n",
    guide_body!(),
    "<!-- mimirbase:end -->\n"
);

/// The guide in a few sentences, for the MCP server's `instructions` (R-3.3.74).
pub const GUIDE_ESSENTIALS: &str = "Tasks and notes in markdown vaults (Mimirbase). Read the resource mimirbase://guide for the full guide: the file format, every task token, the query language and the tools. Pass the rev from read_note or get_task back as expected_rev when writing, and prefer edit_note over write_note. Never remove or change @id tokens, and never copy one onto a new task. To complete a recurring task use complete_task; don't add its next instance yourself.";

/// The reference the full guide adds after [`GUIDE_BODY`] (R-3.3.73): every token, dates and
/// times, recurrence, links, projects and the query language (docs/spec/01-vault-format.md,
/// docs/spec/02-queries.md).
pub const GUIDE_REFERENCE: &str = r#"## Task tokens

Tokens are `@key(value)`, or `@key` on its own for a flag. They may appear anywhere on the line;
the canonical place is at the end, in this order. The task's title is the line without them.

| Token | Meaning | Example |
|-------|---------|---------|
| `@status(name)` | an open task's in-between status, one of the config's `statuses` | `@status(Blocked)` |
| `@start(date)` | not actionable before this date | `@start(2026-12-01)` |
| `@due(date)` | due date, optionally with a time | `@due(2026-11-28)`, `@due(2026-11-28T14:00Z)` |
| `@remind(datetime)` | a reminder; more than one allowed | `@remind(2026-11-28T09:00Z)` |
| `@every(rule)` | recurrence (below) | `@every(monday)`, `@every(2w)` |
| `@p(high\|medium\|low)` | priority; no token means none | `@p(high)` |
| `@est(duration)` | estimate | `@est(30m)`, `@est(2h)` |
| `@assign(handle)` | assignee in shared vaults, repeatable | `@assign(sam)` |
| `@project(key)` | the project the task belongs to | `@project(website)` |
| `@done(date)` | when it was completed | `@done(2026-11-25T16:52Z)`, `@done(2026-11-25)` |
| `@cancelled(date)` | when it was cancelled | `@cancelled(2026-11-25)` |
| `@prev(id)` | the previous instance of a recurring task | `@prev(t-3m9a)` |
| `@id(id)` | the task's stable id: `t-` and 4 to 8 lowercase letters or digits | `@id(t-8f2k)` |

Any other `@key(value)` is kept as a custom field and can be queried with `field:key`.

## Dates and times

- A date, `YYYY-MM-DD`, is the same day in every time zone.
- A time in UTC, `YYYY-MM-DDTHH:MMZ`, or with an offset, `2026-11-28T15:00+01:00`, is an
  instant, shown in the reader's zone (`@due(2026-11-28T14:00Z)` is 15:00 in Berlin). The app,
  the command line and MCP take times in the caller's zone and write them in UTC.
- A time without a zone (`2026-11-28T15:00`) shows as written everywhere; `mimirbase lint`
  notes it.

## Recurrence

`@every(...)` takes `day`, `weekday`, weekdays (`monday,thursday`), an interval (`3d`, `2w`,
`6m`, `1y`), `month on 1` or `year on 12-24`. A trailing `!` counts from the completion date
instead of the due date (`@every(2w!)`). Completing the task inserts the next instance directly
above it, with a new `@id` and `@prev(...)` pointing at the done one; a done recurring task that
nothing points at with `@prev` gets its next instance when the vault is next read. Don't delete
done instances that a `@prev(...)` points at.

## Links

| Syntax | Target |
|--------|--------|
| `[[Note title]]` or `[[path/to/note]]` | a note, by path, then file name, then title, ignoring letter case |
| `[[Note#Heading]]` | a heading |
| `[[@t-8f2k]]` | a task, by id |
| `[[Note title\|shown text]]` | a link that shows `shown text` |
| `![[attachments/photo.png]]` | an embedded file; `![[attachments/photo.png\|alt text]]` with its alt text |
| `[text](relative/path.md)` | a standard markdown link |

## Projects

- A folder is a project when its `index.md` has `type: project` in its frontmatter, wherever
  the folder is; it is named after the folder. The `index.md` may also set `key:` (what
  `@project(...)` names), `title:` and `status:` (`active`, `paused`, `done`, `archived`). The
  open tasks of a `done` or `archived` project, and of the projects inside it, are left out of
  every task list and query unless the query names the project (`project:birthday`); search
  still finds them. `mimirbase project status <project> <status>` sets it.
- A marked folder inside a project is a sub-project; other folders inside it are plain folders.
- `mimirbase project mark <folder>` writes the marker (creating the `index.md` when missing),
  `mimirbase project unmark <folder>` removes it again; `mimirbase project new <name> --in
  <folder>` makes a new project folder.
- A task belongs to the project its `@project(key)` names, else to the project folder it is in,
  else to none: then it shows in the Inbox. Subtasks belong to their parent's project. Linking
  to a project does not make a task part of it.

## Queries

Saved views, search, `mimirbase ls` and the MCP tool `query_tasks` share one filter language.
Terms separated by spaces must all match; `or` combines terms, `-` negates one, parentheses
group. Bare words and `"quoted phrases"` match a task's title and description.

| Term | Matches |
|------|---------|
| `is:open`, `is:done`, `is:cancelled` | status |
| `due:today`, `due:overdue`, `due:tomorrow`, `due:none` | due date |
| `due:<=2026-12-01`, `due:>=today`, `due:next7d`, `due:this-week` | due date ranges |
| `start:<=today` | actionable now |
| `done:last7d` | completed in the last 7 days |
| `p:high`, `p:>=medium` | priority (`>=medium` is high and medium) |
| `status:Blocked`, `status:"In progress"`, `status:none` | an open task's in-between status |
| `#writing` | a tag, nested tags included |
| `in:projects/` | a path prefix |
| `note:"Website relaunch"` | tasks in that note |
| `project:website`, `project:none` | tasks in a project (by key or title), or in none |
| `links:[[Landing page]]` | tasks that link to a note |
| `assign:sam`, `assign:none` | assignee |
| `has:due`, `has:remind`, `has:every` | the token is present |
| `field:est>1h` | a built-in or custom field |

Sort with `sort: due, p` (also `completed`, newest first) and group with
`group: project | due | done | status | none`. A saved view is a note with a `query` block:

````markdown
# Today

```query
(due:<=today or start:today) is:open
sort: p, due
group: project
```
````
"#;

/// The full guide's closing dos and don'ts (R-3.3.73).
pub const GUIDE_RULES: &str = r"## Dos and don'ts

- Do keep every `@id(...)` and note `id:` as it is; never copy one onto a new task.
- Do keep tokens and frontmatter keys you don't know: they are someone's data.
- Do change only the lines you mean to change; leave the rest of a file as it is.
- Do pass the `rev` you read back as `expected_rev` when writing through MCP; on a mismatch,
  read the note again and redo your change on its current text.
- Do run `mimirbase lint` after editing files, and fix what it reports.
- Don't add the next instance of a recurring task; complete it and the app adds it.
- Don't edit `.mimirbase/local/`, and don't write membership, passwords or tokens into the
  vault.
- Don't resolve a sync conflict callout (`> [!conflict]`) by deleting one side without
  reading both.
";

/// What [`refreshed_agents_md`] found in an `AGENTS.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideBlock {
    /// No complete managed block: no start marker, or no end marker after it.
    Missing,
    /// A block whose version line is missing or unreadable.
    Unversioned,
    /// A block of this version.
    Version(u32),
}

/// The managed block's span in `text`: the byte range between the end of [`GUIDE_START`] and the
/// start of [`GUIDE_END`], the first of each.
fn block_span(text: &str) -> Option<(usize, usize)> {
    let start = text.find(GUIDE_START)? + GUIDE_START.len();
    let end = start + text[start..].find(GUIDE_END)?;
    Some((start, end))
}

/// What managed block `text` (an `AGENTS.md`) has, and its version (R-3.3.71).
#[must_use]
pub fn guide_block(text: &str) -> GuideBlock {
    let Some((start, end)) = block_span(text) else {
        return GuideBlock::Missing;
    };
    let inner = text[start..end].trim_start_matches(['\r', '\n']);
    inner
        .lines()
        .next()
        .and_then(|l| l.trim_end().strip_prefix(VERSION_PREFIX))
        .and_then(|l| l.strip_suffix(VERSION_SUFFIX))
        .and_then(|v| v.parse().ok())
        .map_or(GuideBlock::Unversioned, GuideBlock::Version)
}

/// `text` (an `AGENTS.md`) with its managed block replaced by this version's (R-3.3.72), or
/// `None` when it is to be left alone: it has no complete block, its block is of this version or
/// a newer one (an edit inside a block of this version is kept), or the result would be the same
/// text. Everything before the start marker and from the end marker on is kept byte for byte;
/// the block's lines end in CRLF when the start marker's line does.
#[must_use]
pub fn refreshed_agents_md(text: &str) -> Option<String> {
    match guide_block(text) {
        GuideBlock::Missing => return None,
        GuideBlock::Version(v) if v >= GUIDE_VERSION => return None,
        GuideBlock::Unversioned | GuideBlock::Version(_) => {}
    }
    let (start, end) = block_span(text)?;
    let ours = &AGENTS_MD[GUIDE_START.len()..AGENTS_MD.len() - GUIDE_END.len() - 1];
    let ours = if text[start..].starts_with("\r\n") {
        ours.replace('\n', "\r\n")
    } else {
        ours.to_owned()
    };
    let new = format!("{}{ours}{}", &text[..start], &text[end..]);
    (new != text).then_some(new)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use proptest::prelude::*;

    use super::*;
    use crate::vault::ContentHash;

    /// The hash of [`GUIDE_BODY`] at each version. A change of the text without a new version
    /// fails here: add the new version and its hash, and raise [`GUIDE_VERSION`] (R-3.3.72).
    const BODY_HASHES: [(u32, &str); 4] = [
        (
            1,
            "74bbf4f06a3fe9a74aea8ae94eb80faffa56aefc8c4fb722e83bcd9e2f1ebdb1",
        ),
        (
            2,
            "88a5096b385aba89c219e20395b8ea4e0073f8ff2ed0ccbdaf5196627bd94c9a",
        ),
        // Projects are marked folders, no `projects/` folder
        // (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
        (
            3,
            "3ede3ec0302efa4819e3d01c82f37cee9855ca6998e18f7b108fd2c441c9f9e5",
        ),
        // Statuses, named priorities and done or archived projects
        // (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md,
        // docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md).
        (
            4,
            "58db0563221c96b8c110fbb77d8f38b1d9683d2b648adce8b5ca71f4a650d149",
        ),
    ];

    #[test]
    fn r_3_3_72_the_body_s_hash_is_pinned_to_its_version() {
        let (version, hash) = BODY_HASHES[BODY_HASHES.len() - 1];
        assert_eq!(version, GUIDE_VERSION);
        assert_eq!(ContentHash::of(GUIDE_BODY.as_bytes()).to_hex(), hash);
    }

    #[test]
    fn r_3_3_71_agents_md_is_the_versioned_block() {
        assert_eq!(
            AGENTS_MD,
            format!(
                "{GUIDE_START}\n{VERSION_PREFIX}{GUIDE_VERSION}{VERSION_SUFFIX}\n{GUIDE_BODY}{GUIDE_END}\n"
            )
        );
        assert_eq!(guide_block(AGENTS_MD), GuideBlock::Version(GUIDE_VERSION));
        assert_eq!(refreshed_agents_md(AGENTS_MD), None);
    }

    /// An older version's block around `user` text.
    fn old_file(before: &str, inner: &str, after: &str) -> String {
        format!("{before}{GUIDE_START}{inner}{GUIDE_END}{after}")
    }

    #[test]
    fn r_3_3_72_an_older_block_is_replaced_and_the_rest_kept() {
        let text = old_file(
            "My preface\n\n",
            "\n<!-- mimirbase:guide-version 0 -->\n# Old guide\n",
            "\n\n## Our team's rules\n\nAsk Sam first.\n",
        );
        let new = refreshed_agents_md(&text).unwrap();
        assert_eq!(
            new,
            format!("My preface\n\n{AGENTS_MD}\n## Our team's rules\n\nAsk Sam first.\n")
        );
        assert_eq!(refreshed_agents_md(&new), None);
    }

    #[test]
    fn r_3_3_72_a_block_without_a_version_line_is_replaced() {
        let text = old_file("", "\nhand-made\n", "\n");
        assert_eq!(guide_block(&text), GuideBlock::Unversioned);
        assert_eq!(refreshed_agents_md(&text).unwrap(), AGENTS_MD);
    }

    #[test]
    fn r_3_3_72_this_or_a_newer_version_and_missing_markers_are_left_alone() {
        // An edit inside a block of this version is kept until a newer version replaces it.
        let edited = AGENTS_MD.replace("Write UTF-8", "Write UTF-8 (we mean it)");
        assert_eq!(refreshed_agents_md(&edited), None);
        let newer = old_file(
            "",
            &format!(
                "\n{VERSION_PREFIX}{}{VERSION_SUFFIX}\n# Newer\n",
                GUIDE_VERSION + 1
            ),
            "\n",
        );
        assert_eq!(guide_block(&newer), GuideBlock::Version(GUIDE_VERSION + 1));
        assert_eq!(refreshed_agents_md(&newer), None);
        for text in [
            "# My own rules\n",
            "<!-- mimirbase:start -->\nno end marker\n",
            "<!-- mimirbase:end -->\n<!-- mimirbase:start -->\n",
        ] {
            assert_eq!(guide_block(text), GuideBlock::Missing, "{text}");
            assert_eq!(refreshed_agents_md(text), None, "{text}");
        }
    }

    #[test]
    fn r_3_3_72_a_crlf_block_stays_crlf() {
        let text = old_file("Intro\r\n", "\r\n# Old\r\n", "\r\nMine\r\n");
        let new = refreshed_agents_md(&text).unwrap();
        let block = AGENTS_MD.trim_end_matches('\n').replace('\n', "\r\n");
        assert_eq!(new, format!("Intro\r\n{block}\r\nMine\r\n"));
        assert_eq!(refreshed_agents_md(&new), None);
    }

    /// Text that holds neither marker.
    fn user_text() -> impl Strategy<Value = String> {
        "[a-z <!>\\-:\r\n#é]{0,60}".prop_filter("no marker", |s| {
            !s.contains(GUIDE_START) && !s.contains(GUIDE_END)
        })
    }

    proptest! {
        // R-3.3.72: the text outside the markers is kept byte for byte, the block becomes this
        // version's, and a second refresh changes nothing.
        #[test]
        fn refresh_keeps_user_text_and_is_idempotent(
            before in user_text(),
            old in user_text(),
            after in user_text(),
            crlf in any::<bool>(),
            version in prop::option::of(0..GUIDE_VERSION),
        ) {
            let eol = if crlf { "\r\n" } else { "\n" };
            let version_line = version.map_or_else(String::new, |v| format!("{VERSION_PREFIX}{v}{VERSION_SUFFIX}{eol}"));
            let text = old_file(&before, &format!("{eol}{version_line}{old}"), &after);
            let new = refreshed_agents_md(&text).unwrap_or_else(|| text.clone());
            let head = format!("{before}{GUIDE_START}");
            let tail = format!("{GUIDE_END}{after}");
            prop_assert!(new.starts_with(&head));
            prop_assert!(new.ends_with(&tail));
            prop_assert_eq!(guide_block(&new), GuideBlock::Version(GUIDE_VERSION));
            let inner = &new[before.len() + GUIDE_START.len()..new.len() - after.len() - GUIDE_END.len()];
            let ours = &AGENTS_MD[GUIDE_START.len()..AGENTS_MD.len() - GUIDE_END.len() - 1];
            prop_assert_eq!(inner, ours.replace('\n', eol));
            prop_assert_eq!(refreshed_agents_md(&new), None);
        }
    }
}
