//! The files `mimirbase init` creates besides the config (R-3.3.3): `AGENTS.md`, the inbox and the
//! default views. The text follows docs/spec/01-vault-format.md and docs/spec/02-queries.md.

/// `AGENTS.md`: a short, agent-oriented summary of the vault format (01 "AGENTS.md").
pub const AGENTS_MD: &str = r#"# Working in this vault

This folder is a Mimirbase vault: a task manager and notebook kept as plain markdown. People, the app and agents
edit the same files, so follow these conventions. `mimirbase lint` checks them.

## Notes

- Every `.md` file is a note. Its title is the first `# Heading`, or the file name.
- Optional YAML frontmatter at the top. Keep `id: n-…` if it is there.
- Link notes with `[[Note title]]`. Tag with `#tag` (nested: `#work/client`).
- Paths must work on every system: no `\ : * ? " < > |`, no trailing dots or spaces, no names
  like `CON` or `NUL`, and no two names that differ only in letter case.
- Write UTF-8 with LF line endings.

## Tasks

A task is a list item with a checkbox:

```markdown
- [ ] Draft copy for [[Landing page]] #writing @due(2026-11-28) @p(1) @id(t-8f2k)
```

- Status: `[ ]` open, `[x]` done, `[-]` cancelled.
- Metadata are `@key(value)` tokens, best placed at the end of the line: `@start(date)`,
  `@due(date)` or `@due(2026-11-28T14:00Z)`, `@remind(datetime)`, `@every(rule)`, `@p(1-4)`
  (1 is highest), `@est(30m)`, `@assign(handle)`, `@project(key)`, `@done(date)`,
  `@cancelled(date)`, `@prev(id)`, `@id(id)`. Unknown tokens are kept.
- Dates are `YYYY-MM-DD`, the same day in every time zone. Write times in UTC,
  `YYYY-MM-DDTHH:MMZ` (`@due(2026-11-28T14:00Z)` is 15:00 in Berlin), or with an offset
  (`2026-11-28T15:00+01:00`); each is shown in the reader's zone. A time without a zone
  (`2026-11-28T15:00`) shows as written everywhere, and `mimirbase lint` notes it.
- Indented checkbox items are subtasks; indented plain lines are the task's description.

## Never remove or change `@id(...)`

`@id` (and a note's `id:`) is how the app, links and sync follow a task or note. Keep it when you
edit, move or reword a line. New tasks may go without one; the app adds it. Never copy an `@id`
onto a new task.

## Recurring tasks

`@every(...)` takes `day`, `weekday`, weekdays (`monday,thursday`), `2w`-style intervals,
`month on 1` or `year on 12-24`; a trailing `!` counts from the completion date.

To complete a recurring task, changing `[ ]` to `[x]` is enough: the app inserts the next
instance above it, with `@prev(...)` pointing at the done one. Don't create the next instance
yourself, and don't delete done instances that a `@prev(...)` points at.

## Where to put things

- New tasks without a better home go to the inbox, `Inbox.md` (see `inbox` in
  `.mimirbase/config.toml`).
- Tasks for a project go under its `## Tasks` heading. A project is a note with
  `type: project` in its frontmatter, or a folder whose `index.md` has it.
- Daily notes live under `daily/`, saved views (notes with a `query` block) under `views/`.
- Don't edit anything in `.mimirbase/local/`: it is this device's cache and history.

## Files and images

Put images, PDFs and other files in `attachments/` (see `attachments` in `.mimirbase/config.toml`)
and link them from a note with their full path: `![[attachments/receipt.pdf]]` shows the file
in the note, `[[attachments/receipt.pdf]]` links to it. Keep file names portable, as above.
`mimirbase attach <file> --note <note>` copies a file in and adds the link for you.

## Check your work

Run `mimirbase lint` after editing. It reports malformed tokens, invalid dates, duplicate ids,
broken links and recurring tasks missing their next instance; `mimirbase lint --fix` writes the
canonical forms.
"#;

/// `Inbox.md`, the default capture target (01 "Layout").
pub const INBOX_MD: &str = "# Inbox\n";

/// `views/Today.md`, the Today view (02 "Saved views are markdown files").
pub const TODAY_MD: &str = "# Today\n\n```query\n(due:<=today or start:today) is:open\nsort: p, due\ngroup: project\n```\n";

/// `views/Upcoming.md`: every open task with a due date, overdue ones first, by day
/// (docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md).
pub const UPCOMING_MD: &str =
    "# Upcoming\n\n```query\nhas:due is:open\nsort: due, p\ngroup: due\n```\n";

/// `views/By project.md`: every open task, dated or not, by project (the same decision).
pub const BY_PROJECT_MD: &str =
    "# By project\n\n```query\nis:open\nsort: due, p\ngroup: project\n```\n";

/// The files `mimirbase init` creates besides the config and the inbox (whose path the config
/// sets), by path, in the order it writes them.
pub const INIT_FILES: [(&str, &str); 4] = [
    ("AGENTS.md", AGENTS_MD),
    ("views/Today.md", TODAY_MD),
    ("views/Upcoming.md", UPCOMING_MD),
    ("views/By project.md", BY_PROJECT_MD),
];
