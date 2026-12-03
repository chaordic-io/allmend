// SPDX-License-Identifier: AGPL-3.0-or-later
//! Creating tasks, and where new lines go (R-3.1.43, R-3.1.44).

use serde::{Deserialize, Serialize};

use super::set::{NoteSet, TaskRef};
use super::task::with_id;
use super::{Changes, Ids, OpError, OpOutcome};
use crate::format::{ParsedNote, add_token_in_line, parse_task_line, set_token_in_line};
use crate::ids::IdGen;
use crate::paths::VaultPath;

/// Where a new or moved task goes (R-3.1.43).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Target {
    /// The end of the inbox note (created if missing).
    Inbox,
    /// A note (created if missing): at its end, or at the end of the section under the first
    /// heading with this text (the heading is added at the end of the note if missing).
    Note {
        /// The note.
        path: VaultPath,
        /// The heading text.
        heading: Option<String>,
    },
    /// A project's note (its `index.md`, created as `# <title>` when missing), at the end of the
    /// section `section`, or of its tasks heading (frontmatter `tasks_heading`), added as
    /// `## …` if missing; with neither, at the end of the note (R-3.1.43).
    Project {
        /// The project key.
        key: String,
        /// The section heading.
        section: Option<String>,
    },
    /// As the last subtask of a task.
    Under {
        /// The parent task.
        parent: TaskRef,
    },
    /// Directly before a task, at its indentation, in its note (R-3.6.16).
    Before {
        /// The task to go before.
        task: TaskRef,
    },
}

/// A task to create: a title and tokens, as `(key, value)` (`None` for a flag). A key given
/// more than once gets a token for each value, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTask {
    /// The title (tags and links allowed; no line breaks).
    pub title: String,
    /// Tokens to set, in order.
    pub tokens: Vec<(String, Option<String>)>,
}

impl NewTask {
    /// Its `@start`, `@due` and `@remind` times as they are stored: a time given without a
    /// zone is a local time in `zone`, and every time is written in UTC (R-3.1.62); see
    /// [`super::stored_value`]. Each entry point applies this where values enter.
    pub fn store_times(&mut self, zone: &jiff::tz::TimeZone) {
        for (key, value) in &mut self.tokens {
            if let Some(v) = value {
                *v = super::stored_value(key, v, zone, &[]);
            }
        }
    }
}

/// Where lines get inserted.
pub(crate) struct Insertion {
    pub(crate) path: VaultPath,
    /// Byte offset in the note's text; 0 for a note to create.
    pub(crate) offset: usize,
    /// Text that goes before the inserted lines (a missing newline, a new heading).
    pub(crate) prefix: String,
    /// Indentation for the inserted task line.
    pub(crate) indent: String,
    /// Whether the note does not exist yet.
    pub(crate) create: bool,
}

/// The offset after the last line of `note`, and a `\n` if that line has no terminator.
fn end_of(note: &ParsedNote) -> (usize, String) {
    let src = note.source();
    let prefix = if src.is_empty() || src.ends_with(['\n', '\r']) {
        ""
    } else {
        "\n"
    };
    (src.len(), prefix.to_owned())
}

/// The offset after the last non-blank line of the section under heading `h`.
fn section_end(note: &ParsedNote, h: usize) -> (usize, String) {
    let heading = &note.headings[h];
    let src = note.source();
    let next = note.headings[h + 1..]
        .iter()
        .find(|o| o.level <= heading.level)
        .map_or(src.len(), |o| o.span.start);
    let last = note
        .lines()
        .iter()
        .filter(|l| l.start >= heading.span.start && l.end <= next.max(heading.span.end))
        .rfind(|l| !src[l.start..l.content_end].trim().is_empty());
    match last {
        Some(l) if l.end > l.content_end => (l.end, String::new()),
        Some(l) => (l.end, "\n".to_owned()),
        None => (heading.span.end, String::new()),
    }
}

/// Where to insert under `heading` in `note`, adding the heading when it is missing.
fn under_heading(note: &ParsedNote, heading: &str) -> (usize, String) {
    if let Some(h) = note.headings.iter().position(|x| x.text == heading) {
        return section_end(note, h);
    }
    let (offset, mut prefix) = end_of(note);
    let src = note.source();
    let blank_before = src.is_empty()
        || src.ends_with("\n\n")
        || src.ends_with("\r\n\r\n")
        || src.ends_with("\r\r");
    if !blank_before {
        prefix.push('\n');
    }
    prefix.push_str("## ");
    prefix.push_str(heading);
    prefix.push('\n');
    (offset, prefix)
}

/// Refuses a path a note operation may not write (R-3.1.57: notes are `.md` files): a file
/// that is not markdown, or one inside a hidden folder or named with a leading dot (`.allmend/`,
/// `.git/`, `.github/`), which are not notes (R-3.3.13). Without this, the note operations
/// would let an agent write any file in the vault.
///
/// # Errors
/// [`OpError::NotANote`].
pub(crate) fn require_note_path(path: &VaultPath) -> Result<(), OpError> {
    if path.is_markdown() && !path.as_str().split('/').any(|s| s.starts_with('.')) {
        Ok(())
    } else {
        Err(OpError::NotANote(path.clone()))
    }
}

/// A section heading as given to an operation, trimmed: one line, not empty (R-3.1.41,
/// R-3.1.43).
fn heading_text(heading: &str) -> Result<&str, OpError> {
    let h = heading.trim();
    if h.is_empty() || h.contains(['\n', '\r']) {
        return Err(OpError::InvalidHeading(heading.to_owned()));
    }
    Ok(h)
}

pub(crate) fn insertion_point(set: &NoteSet<'_>, target: &Target) -> Result<Insertion, OpError> {
    let in_note = |path: &VaultPath, heading: Option<&str>| -> Result<Insertion, OpError> {
        require_note_path(path)?;
        let heading = heading.map(heading_text).transpose()?;
        Ok(in_note_at(set, path, heading))
    };
    match target {
        Target::Inbox => in_note(set.inbox(), None),
        Target::Note { path, heading } => in_note(path, heading.as_deref()),
        Target::Project { key, section } => {
            let p = set
                .projects()
                .by_key(key)
                .ok_or_else(|| OpError::UnknownProject(key.clone()))?;
            let heading = section
                .clone()
                .or_else(|| set.get(&p.note).and_then(|n| n.note().tasks_heading));
            // A project always has its `index.md`: it is what marks the folder (R-3.1.36).
            in_note(&p.note, heading.as_deref())
        }
        Target::Under { parent } => under_task(set, parent),
        Target::Before { task } => before_task(set, task),
    }
}

/// The start of `task`'s line, at its indentation (R-3.6.16).
fn before_task(set: &NoteSet<'_>, task: &TaskRef) -> Result<Insertion, OpError> {
    let (note, t) = set.task(task)?;
    let line = &note.source()[t.location.line_span.range()];
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    Ok(Insertion {
        path: task.path.clone(),
        offset: t.location.line_span.start,
        prefix: String::new(),
        indent: indent.to_owned(),
        create: false,
    })
}

fn in_note_at(set: &NoteSet<'_>, path: &VaultPath, heading: Option<&str>) -> Insertion {
    match set.get(path) {
        None => {
            let prefix = heading.map_or_else(String::new, |h| format!("## {h}\n"));
            Insertion {
                path: path.clone(),
                offset: 0,
                prefix,
                indent: String::new(),
                create: true,
            }
        }
        Some(n) => {
            let (offset, prefix) = match heading {
                Some(h) => under_heading(n, h),
                None => end_of(n),
            };
            Insertion {
                path: path.clone(),
                offset,
                prefix,
                indent: String::new(),
                create: false,
            }
        }
    }
}

fn under_task(set: &NoteSet<'_>, parent: &TaskRef) -> Result<Insertion, OpError> {
    let (note, t) = set.task(parent)?;
    let line = &note.source()[t.location.line_span.range()];
    let content = parse_task_line(line).map_or(0, |l| l.checkbox.saturating_sub(1));
    let indent: String = line[..content]
        .chars()
        .map(|c| if c == '\t' { '\t' } else { ' ' })
        .collect();
    let end = t.location.span.end;
    let src = note.source();
    let prefix = if end == src.len() && !src.ends_with(['\n', '\r']) {
        "\n"
    } else {
        ""
    };
    Ok(Insertion {
        path: parent.path.clone(),
        offset: end,
        prefix: prefix.to_owned(),
        indent,
        create: false,
    })
}

/// Adds `lines` (each ending in `\n`) at `at`.
pub(crate) fn insert(changes: &mut Changes, at: &Insertion, lines: &str) {
    let text = format!("{}{lines}", at.prefix);
    if at.create {
        changes.create(&at.path, &text);
    } else {
        changes.edit(&at.path, crate::format::Edit::insert(at.offset, text));
    }
}

/// The task line for `task`, with `indent`, validated to read back as given.
pub(crate) fn new_task_line(indent: &str, task: &NewTask) -> Result<String, OpError> {
    let title = task.title.trim();
    if title.contains(['\n', '\r']) {
        return Err(OpError::InvalidTitle(task.title.clone()));
    }
    let mut line = if title.is_empty() {
        format!("{indent}- [ ]")
    } else {
        format!("{indent}- [ ] {title}")
    };
    if parse_task_line(&line).is_none_or(|p| p.title != title || !p.tokens.is_empty()) {
        return Err(OpError::InvalidTitle(task.title.clone()));
    }
    for (k, (key, value)) in task.tokens.iter().enumerate() {
        // A key given again adds another token (`@remind`, `@assign`, a repeated unknown key)
        // instead of replacing the first one, so no given token is dropped.
        line = if task.tokens[..k].iter().any(|(earlier, _)| earlier == key) {
            add_token_in_line(&line, key, value.as_deref())?
        } else {
            set_token_in_line(&line, key, value.as_deref())?
        };
    }
    Ok(line)
}

/// Creates a task at `target` (R-3.1.43), with a new `@id`. The title must read back as
/// written: it may not contain a line break or text that parses as a token.
///
/// # Errors
/// [`OpError::InvalidTitle`], a token error, [`OpError::UnknownProject`], or a missing parent.
pub fn create_task(
    set: &NoteSet<'_>,
    task: &NewTask,
    target: &Target,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let at = insertion_point(set, target)?;
    let line = new_task_line(&at.indent, task)?;
    let mut ids = Ids::new(set, id_gen);
    let (line, id) = with_id(&line, &mut ids)?;
    let mut changes = Changes::default();
    insert(&mut changes, &at, &format!("{line}\n"));
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id: id,
        ..OpOutcome::default()
    })
}

/// Adds task lines where [`create_task`] would put a task at `target` (R-3.10.39): `lines`
/// gets the title of the note they go into (its file stem when it is still to be made) and gives
/// the lines, each ending in `\n`, at the left margin; they are indented as a task there is. No
/// line gets an `@id`.
///
/// # Errors
/// As [`create_task`]'s target; [`OpError::NoTasks`] when `lines` gives none.
pub fn add_task_lines(
    set: &NoteSet<'_>,
    target: &Target,
    template: &VaultPath,
    lines: &dyn Fn(&str) -> String,
) -> Result<OpOutcome, OpError> {
    let at = insertion_point(set, target)?;
    let title = set
        .get(&at.path)
        .map_or_else(|| at.path.file_stem().to_owned(), |n| n.title.clone());
    let block = lines(&title);
    if block.trim().is_empty() {
        return Err(OpError::NoTasks(template.clone()));
    }
    let mut indented = String::with_capacity(block.len());
    for l in block.split_inclusive('\n') {
        indented.push_str(&at.indent);
        indented.push_str(l);
    }
    let mut changes = Changes::default();
    insert(&mut changes, &at, &indented);
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// Appends text to a note (R-3.1.57): at its end, or at the end of the section under the first
/// heading with this exact text (the heading is added as `## heading` if missing); a missing note
/// is created. Line breaks in `text` become LF and it ends with one (the session gives them the
/// note's own ending, [`super::adopt_line_endings`]). Nothing else changes.
///
/// # Errors
/// [`OpError::NotANote`] for a path that is not a note; [`OpError::InvalidHeading`].
pub fn append_to_note(
    set: &NoteSet<'_>,
    path: &VaultPath,
    text: &str,
    heading: Option<&str>,
) -> Result<OpOutcome, OpError> {
    let at = insertion_point(
        set,
        &Target::Note {
            path: path.clone(),
            heading: heading.map(str::to_owned),
        },
    )?;
    let mut lines = text.replace("\r\n", "\n").replace('\r', "\n");
    if !lines.ends_with('\n') {
        lines.push('\n');
    }
    let mut changes = Changes::default();
    insert(&mut changes, &at, &lines);
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}
