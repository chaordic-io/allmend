// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vault validation and canonical fixes, `allmend lint` (R-3.1.54 to R-3.1.56).
//!
//! [`lint`] reports problems as [`Diagnostic`]s with stable [`Code`]s and spans; [`fix`]
//! returns the span edits that write canonical forms (01 "Validation").

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::format::{Edit, ParsedNote, parse_task_line, render_task_line, set_token_in_line};
use crate::ids::{IdGen, IdOccurrence, IdOwner, TaskId, find_duplicate_ids, plan_id_repairs};
use crate::model::{KnownKey, LinkKind, Span, Task};
use crate::ops::{Changes, FileTable, Ids, NoteSet, OpError, OpOutcome, hides_tasks, prev_targets};
use crate::paths::{VaultPath, find_case_collisions};
use crate::project::{ProjectIssue, Projects};
use crate::recurrence::Rule;
use crate::vault::{CONFIG_PATH, GuideBlock, VaultConfig, guide_block};

mod blockers;
mod procedures;

pub(crate) use procedures::procedure_problems;

/// How much a diagnostic matters. A vault is lint-clean when it has no errors or warnings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Data is wrong or ambiguous.
    Error,
    /// Something probably needs attention.
    Warning,
    /// Information: a form that `fix` would rewrite canonically, an unused attachment.
    Info,
}

/// What a diagnostic is about. The `as_str` codes are stable: tools and agents match on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    /// `invalid-frontmatter`: the YAML cannot be read.
    InvalidFrontmatter,
    /// `malformed-token`: text that looks like a known token but is not one (`@due(2026`).
    MalformedToken,
    /// `invalid-date`: a date token whose value is not a date.
    InvalidDate,
    /// `invalid-token-value`: another known token with an invalid value.
    InvalidTokenValue,
    /// `invalid-recurrence`: an `@every` rule that cannot be read.
    InvalidRecurrence,
    /// `duplicate-id`: an id already used earlier in path order.
    DuplicateId,
    /// `broken-link`: a link to a note or file that does not exist.
    BrokenLink,
    /// `broken-heading-link`: a link to a heading the note does not have.
    BrokenHeadingLink,
    /// `broken-task-link`: a `[[@id]]` link to no task.
    BrokenTaskLink,
    /// `missing-next-instance`: a done recurring task without a next instance.
    MissingNextInstance,
    /// `unknown-project`: `@project(key)` naming no project.
    UnknownProject,
    /// `duplicate-project-key`: two projects declare the same key.
    DuplicateProjectKey,
    /// `invalid-project-key`: a project `key:` that cannot be used.
    InvalidProjectKey,
    /// `unportable-path`: a path that breaks the portable-path rules.
    UnportablePath,
    /// `path-not-nfc`: a path not in Unicode NFC.
    PathNotNfc,
    /// `case-collision`: paths that differ only in letter case.
    CaseCollision,
    /// `conflict-callout`: an unresolved sync conflict.
    ConflictCallout,
    /// `non-canonical-task`: a task line not in canonical form.
    NonCanonicalTask,
    /// `unused-attachment`: a file in the attachments folder that nothing links to
    /// (information only, R-3.1.59).
    UnusedAttachment,
    /// `single-note-project`: a note with `type: project` that is not a folder's `index.md`, so
    /// no longer a project (R-3.1.36); `lint --fix` moves it to `<Name>/index.md` beside it.
    SingleNoteProject,
    /// `floating-time`: a `@start`, `@due` or `@remind` time without a zone, shown as written
    /// in every zone (information only, R-3.1.62).
    FloatingTime,
    /// `agents-md-unmanaged`: the root `AGENTS.md` has no `<!-- allmend:start -->` …
    /// `<!-- allmend:end -->` block, so Allmend does not keep its guide current there
    /// (information only, R-3.3.72).
    AgentsMdUnmanaged,
    /// `unknown-status`: an open task's `@status` names no status of the vault (R-3.1.65).
    UnknownStatus,
    /// `status-on-closed-task`: a done or cancelled task still has `@status`, which is ignored
    /// (information only, R-3.1.65).
    StatusOnClosedTask,
    /// `invalid-project-status`: a project's `status:` is none of `active`, `paused`, `done`,
    /// `archived`; it counts as active (R-3.1.67).
    InvalidProjectStatus,
    /// `unknown-blocker`: an open task's `@blocked-by` id no task of the vault has; it blocks
    /// nothing (R-3.1.70).
    UnknownBlocker,
    /// `blocker-cycle`: an open task's blockers lead back to it through open tasks (R-3.1.70).
    BlockerCycle,
    /// `daily-note-pattern`: the config's `daily_note` names no note (R-3.1.74), so "Today's
    /// note" and `allmend daily` can't open one.
    DailyNotePattern,
    /// `procedure-missing-section`: a procedure's option points at no `##` section of it
    /// (R-3.1.80), so choosing it adds nothing.
    ProcedureMissingSection,
    /// `procedure-unknown-input`: a `{{…}}` in a procedure's steps that is no input and no
    /// template variable (R-3.1.80); a run keeps it as written.
    ProcedureUnknownInput,
    /// `procedure-invalid-inputs`: a procedure's `inputs:` is not a list of names (R-3.1.80).
    ProcedureInvalidInputs,
    /// `unknown-procedure`: a run's `@procedure` names no procedure (R-3.1.80).
    UnknownProcedure,
    /// `procedure-branch-pending`: a run's decision is done with an option ticked whose branch
    /// is not in the run (R-3.1.80); `lint --fix` adds it.
    ProcedureBranchPending,
    /// `procedure-loop`: a section was added to one run more than ten times (R-3.1.80).
    ProcedureLoop,
    /// `invalid-members-file`: `.allmend/members.json` can't be read, so the vault's
    /// collaborators list is empty and the file is never saved over (R-3.1.84).
    InvalidMembersFile,
    /// `invalid-member-entry`: an entry of `.allmend/members.json` is skipped: no valid handle,
    /// or one listed twice (R-3.1.84).
    InvalidMemberEntry,
    /// `members-file-on-server`: a vault on a sync server has a `.allmend/members.json`; its
    /// people are its members, so the collaborators are leftovers (R-3.1.84).
    MembersFileOnServer,
    /// `sync-conflict-copy`: a file sync tool's conflict copy of a file (R-3.1.86); a person
    /// chooses what to keep in the app's conflict card, an agent leaves it.
    SyncConflictCopy,
    /// `possible-sync-conflict-copy`: a note whose name is `OneDrive`'s for a conflict copy of the
    /// note beside it, but ends in no computer name known to share the vault, so it stays a
    /// note (R-3.1.86).
    PossibleSyncConflictCopy,
    /// `git-conflict-markers`: a note with git's `<<<<<<<` … `>>>>>>>` conflict markers
    /// (R-3.1.87).
    GitConflictMarkers,
    /// `git-tracks-local-state`: the git repository the vault is in tracks files under
    /// `.allmend/local/`, this computer's own state, which `.allmend/.gitignore` can't untrack
    /// (R-3.3.122); a person runs the one-time fix.
    GitTracksLocalState,
}

impl Code {
    /// Every code.
    pub const ALL: [Code; 41] = [
        Self::InvalidFrontmatter,
        Self::MalformedToken,
        Self::InvalidDate,
        Self::InvalidTokenValue,
        Self::InvalidRecurrence,
        Self::DuplicateId,
        Self::BrokenLink,
        Self::BrokenHeadingLink,
        Self::BrokenTaskLink,
        Self::MissingNextInstance,
        Self::UnknownProject,
        Self::DuplicateProjectKey,
        Self::InvalidProjectKey,
        Self::UnportablePath,
        Self::PathNotNfc,
        Self::CaseCollision,
        Self::ConflictCallout,
        Self::NonCanonicalTask,
        Self::UnusedAttachment,
        Self::SingleNoteProject,
        Self::FloatingTime,
        Self::AgentsMdUnmanaged,
        Self::UnknownStatus,
        Self::StatusOnClosedTask,
        Self::InvalidProjectStatus,
        Self::UnknownBlocker,
        Self::BlockerCycle,
        Self::DailyNotePattern,
        Self::ProcedureMissingSection,
        Self::ProcedureUnknownInput,
        Self::ProcedureInvalidInputs,
        Self::UnknownProcedure,
        Self::ProcedureBranchPending,
        Self::ProcedureLoop,
        Self::InvalidMembersFile,
        Self::InvalidMemberEntry,
        Self::MembersFileOnServer,
        Self::SyncConflictCopy,
        Self::PossibleSyncConflictCopy,
        Self::GitConflictMarkers,
        Self::GitTracksLocalState,
    ];

    /// The stable code string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidFrontmatter => "invalid-frontmatter",
            Self::MalformedToken => "malformed-token",
            Self::InvalidDate => "invalid-date",
            Self::InvalidTokenValue => "invalid-token-value",
            Self::InvalidRecurrence => "invalid-recurrence",
            Self::DuplicateId => "duplicate-id",
            Self::BrokenLink => "broken-link",
            Self::BrokenHeadingLink => "broken-heading-link",
            Self::BrokenTaskLink => "broken-task-link",
            Self::MissingNextInstance => "missing-next-instance",
            Self::UnknownProject => "unknown-project",
            Self::DuplicateProjectKey => "duplicate-project-key",
            Self::InvalidProjectKey => "invalid-project-key",
            Self::UnportablePath => "unportable-path",
            Self::PathNotNfc => "path-not-nfc",
            Self::CaseCollision => "case-collision",
            Self::ConflictCallout => "conflict-callout",
            Self::NonCanonicalTask => "non-canonical-task",
            Self::UnusedAttachment => "unused-attachment",
            Self::SingleNoteProject => "single-note-project",
            Self::FloatingTime => "floating-time",
            Self::AgentsMdUnmanaged => "agents-md-unmanaged",
            Self::UnknownStatus => "unknown-status",
            Self::StatusOnClosedTask => "status-on-closed-task",
            Self::InvalidProjectStatus => "invalid-project-status",
            Self::UnknownBlocker => "unknown-blocker",
            Self::BlockerCycle => "blocker-cycle",
            Self::DailyNotePattern => "daily-note-pattern",
            Self::ProcedureMissingSection => "procedure-missing-section",
            Self::ProcedureUnknownInput => "procedure-unknown-input",
            Self::ProcedureInvalidInputs => "procedure-invalid-inputs",
            Self::UnknownProcedure => "unknown-procedure",
            Self::ProcedureBranchPending => "procedure-branch-pending",
            Self::ProcedureLoop => "procedure-loop",
            Self::InvalidMembersFile => "invalid-members-file",
            Self::InvalidMemberEntry => "invalid-member-entry",
            Self::MembersFileOnServer => "members-file-on-server",
            Self::SyncConflictCopy => "sync-conflict-copy",
            Self::PossibleSyncConflictCopy => "possible-sync-conflict-copy",
            Self::GitConflictMarkers => "git-conflict-markers",
            Self::GitTracksLocalState => "git-tracks-local-state",
        }
    }

    /// The severity of this code (R-3.1.54).
    #[must_use]
    pub const fn severity(self) -> Severity {
        match self {
            Self::InvalidFrontmatter
            | Self::DuplicateId
            | Self::UnportablePath
            | Self::CaseCollision
            | Self::DuplicateProjectKey
            | Self::ProcedureMissingSection => Severity::Error,
            Self::NonCanonicalTask
            | Self::UnusedAttachment
            | Self::FloatingTime
            | Self::StatusOnClosedTask
            | Self::AgentsMdUnmanaged
            | Self::PossibleSyncConflictCopy => Severity::Info,
            _ => Severity::Warning,
        }
    }
}

/// One problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// What it is.
    pub code: Code,
    /// How much it matters.
    pub severity: Severity,
    /// The file, as given (a path that fails validation is reported as written).
    pub path: String,
    /// The 1-based line, for problems inside a note.
    pub line: Option<u32>,
    /// The bytes concerned, for problems inside a note.
    pub span: Option<Span>,
    /// A short English description (the code is what tools match on).
    pub message: String,
}

fn diag(
    code: Code,
    path: &str,
    note: Option<&ParsedNote>,
    span: Option<Span>,
    message: String,
) -> Diagnostic {
    let line = match (note, span) {
        (Some(n), Some(s)) => Some(
            u32::try_from(n.lines().partition_point(|l| l.end <= s.start) + 1).unwrap_or(u32::MAX),
        ),
        _ => None,
    };
    Diagnostic {
        code,
        severity: code.severity(),
        path: path.to_owned(),
        line,
        span,
        message,
    }
}

/// The title with inline code spans removed, for the malformed-token check.
fn without_code(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(i) = rest.find('`') {
        out.push_str(&rest[..i]);
        let run = rest[i..].len() - rest[i..].trim_start_matches('`').len();
        let after = &rest[i + run..];
        let fence = "`".repeat(run);
        let Some(j) = after.find(&fence) else {
            out.push_str(&rest[i..]);
            return out;
        };
        rest = &after[j + run..];
    }
    out.push_str(rest);
    out
}

/// Words of the title that start like a known token but are not tokens (R-3.1.55).
fn malformed(t: &Task) -> Vec<String> {
    without_code(&t.title)
        .split_whitespace()
        .filter_map(|w| {
            let body = w.strip_prefix('@')?;
            let key: String = body
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            key.parse::<KnownKey>().ok().map(|_| w.to_owned())
        })
        .collect()
}

fn is_date_key(key: &str) -> bool {
    matches!(
        key.parse::<KnownKey>(),
        Ok(KnownKey::Start
            | KnownKey::Due
            | KnownKey::Remind
            | KnownKey::Done
            | KnownKey::Cancelled)
    )
}

fn is_conflict_callout(line: &str) -> bool {
    line.trim_start().strip_prefix('>').is_some_and(|r| {
        r.trim_start()
            .to_ascii_lowercase()
            .starts_with("[!conflict]")
    })
}

/// The conflicts file sync tools and git left (R-3.1.86, R-3.1.87): `sync-conflict-copy` for
/// each conflict copy in `copies` (from [`crate::sync_tools::conflict_copies`]),
/// `possible-sync-conflict-copy` for each possible one (a note), and `git-conflict-markers` at
/// the first marker of each note in `set` that has a whole block.
#[must_use]
pub fn lint_sync_conflicts(
    set: &NoteSet<'_>,
    copies: &[(VaultPath, crate::sync_tools::CopyOf)],
) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = copies
        .iter()
        .map(|(copy, of)| {
            let tool = crate::sync_tools::signs(of.tool).name;
            if of.certain {
                diag(
                    Code::SyncConflictCopy,
                    copy.as_str(),
                    None,
                    None,
                    format!(
                        "a {tool} conflict copy of `{}`: choose what to keep in the app (Merge, Keep this, Keep the copy)",
                        of.original
                    ),
                )
            } else {
                diag(
                    Code::PossibleSyncConflictCopy,
                    copy.as_str(),
                    None,
                    None,
                    format!(
                        "may be a {tool} conflict copy of `{}`; it is kept as a note, and a person decides what it is",
                        of.original
                    ),
                )
            }
        })
        .collect();
    for n in set.notes() {
        // At git's first marker, by the rule that reads the blocks (R-3.1.87).
        let Some(start) = crate::sync_tools::markers::has_markers(n.source())
            .then(|| crate::sync_tools::markers::read_markers(n.source()))
            .flatten()
            .map(|m| m.start)
        else {
            continue;
        };
        out.push(diag(
            Code::GitConflictMarkers,
            n.path.as_str(),
            Some(n),
            Some(Span {
                start,
                end: start + 7,
            }),
            "git's conflict markers: choose what to keep in the app, or merge by hand".to_owned(),
        ));
    }
    out
}

/// `git-tracks-local-state` when the git repository the vault is in tracks `files` files under
/// `.allmend/local/` (R-3.3.122), with the one-time fix; `None` for none.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn lint_git_tracked_local(files: usize) -> Option<Diagnostic> {
    (files > 0).then(|| {
        let what = if files == 1 {
            "1 file".to_owned()
        } else {
            format!("{files} files")
        };
        diag(
            Code::GitTracksLocalState,
            concat!(vault_dir!(), "/local"),
            None,
            None,
            format!(
                "git tracks {what} of this computer's own state, which `.allmend/.gitignore` can't untrack: run `{}` once in the vault's folder, then commit",
                crate::sync_tools::git::UNTRACK_LOCAL
            ),
        )
    })
}

/// Whether `n` has a whole block of git's conflict markers (R-3.1.87).
fn is_marked(n: &ParsedNote) -> bool {
    crate::sync_tools::markers::has_markers(n.source())
}

/// The lines inside the blocks of every note in `set` with git's markers (R-3.1.87), by path,
/// each with its side ([`crate::sync_tools::markers::sides`]), read once for all ids. A note
/// without a whole block has none.
fn marked_sides<'a>(
    set: &NoteSet<'a>,
) -> HashMap<&'a VaultPath, Vec<crate::sync_tools::markers::SideLine>> {
    set.notes()
        .iter()
        .filter(|n| is_marked(n))
        .map(|n| (&n.path, crate::sync_tools::markers::sides(n.source())))
        .filter(|(_, lines)| !lines.is_empty())
        .collect()
}

/// The occurrences of one id that are in the same version of their notes: a note with git's
/// markers is two versions (R-3.1.87), so in it an id written on each side of a block is one
/// task, not two (assumed 2026-12-03, not confirmed). Of the lines inside its blocks, only
/// those of the version with the most occurrences count, the first version on a tie; lines in
/// a diff3 base never count, as the base is no version a person keeps; the lines outside the
/// blocks, in every version, all count. Path order is kept. `marked` is [`marked_sides`].
fn one_version_each<'a>(
    marked: &HashMap<&VaultPath, Vec<crate::sync_tools::markers::SideLine>>,
    all: &'a [IdOccurrence],
) -> Vec<&'a IdOccurrence> {
    use crate::sync_tools::markers::Side;
    let mut dropped: HashSet<usize> = HashSet::new();
    let mut paths: Vec<&VaultPath> = all.iter().map(|o| &o.path).collect();
    paths.dedup();
    for path in paths {
        let Some(lines) = marked.get(path) else {
            continue;
        };
        // The lines are in order and do not overlap, so the one holding a position is found
        // by bisection.
        let side_of = |o: &IdOccurrence| {
            let i = lines.partition_point(|(r, _)| r.end <= o.span.start);
            lines
                .get(i)
                .filter(|(r, _)| r.contains(&o.span.start))
                .map(|(_, side)| *side)
        };
        let here: Vec<(usize, Option<Side>)> = all
            .iter()
            .enumerate()
            .filter(|(_, o)| &o.path == path)
            .map(|(i, o)| (i, side_of(o)))
            .collect();
        let count = |side| here.iter().filter(|(_, s)| *s == Some(side)).count();
        let kept = if count(Side::Theirs) > count(Side::Ours) {
            Side::Theirs
        } else {
            Side::Ours
        };
        dropped.extend(
            here.iter()
                .filter(|(_, s)| s.is_some_and(|s| s != kept))
                .map(|(i, _)| *i),
        );
    }
    all.iter()
        .enumerate()
        .filter(|(i, _)| !dropped.contains(i))
        .map(|(_, o)| o)
        .collect()
}

/// Done tasks with a valid `@every` that nothing points at with `@prev` (R-3.1.51).
fn missing_instances<'a>(set: &NoteSet<'a>) -> Vec<(&'a ParsedNote, usize)> {
    let pointed = prev_targets(set);
    let mut out = Vec::new();
    for n in set.notes() {
        for (i, t) in n.tasks.iter().enumerate() {
            if crate::ops::needs_next_instance(t, &pointed) {
                out.push((*n, i));
            }
        }
    }
    out
}

fn has_heading(note: &ParsedNote, heading: &str) -> bool {
    let h = heading.trim().to_lowercase();
    note.headings.iter().any(|x| x.text.to_lowercase() == h)
}

fn lint_links(
    set: &NoteSet<'_>,
    files: Option<&FileTable>,
    n: &ParsedNote,
    out: &mut Vec<Diagnostic>,
) {
    let path = n.path.as_str();
    for link in &n.links {
        match link.kind {
            LinkKind::External => {}
            LinkKind::Task => {
                let found = TaskId::parse(&link.target)
                    .ok()
                    .and_then(|id| set.find_task(&id));
                if found.is_none() {
                    out.push(diag(
                        Code::BrokenTaskLink,
                        path,
                        Some(n),
                        Some(link.span),
                        format!("no task has the id `{}`", link.target),
                    ));
                }
            }
            _ => {
                if let Some(target) = set.resolve_link(&n.path, link) {
                    if let Some(h) = &link.heading
                        && !has_heading(target, h)
                    {
                        out.push(diag(
                            Code::BrokenHeadingLink,
                            path,
                            Some(n),
                            Some(link.span),
                            format!("`{}` has no heading `{h}`", target.path),
                        ));
                    }
                    continue;
                }
                // Files resolve by the one resolver too (R-3.1.49, R-3.1.59).
                let other_file = files.is_some_and(|f| f.resolve(&n.path, link).is_some());
                let attachment = link
                    .target
                    .rsplit('/')
                    .next()
                    .and_then(|n| n.rsplit_once('.'))
                    .is_some_and(|(_, ext)| !ext.eq_ignore_ascii_case("md"));
                if !other_file && (files.is_some() || !attachment) {
                    out.push(diag(
                        Code::BrokenLink,
                        path,
                        Some(n),
                        Some(link.span),
                        format!("nothing at `{}`", link.target),
                    ));
                }
            }
        }
    }
}

/// `@status` on a task (R-3.1.65): a name the vault does not define on an open task, any on a
/// closed one.
fn lint_status(statuses: &[String], n: &ParsedNote, t: &crate::model::Task) -> Option<Diagnostic> {
    let name = t.status_token()?;
    let span = t
        .tokens_with(KnownKey::Status.as_str())
        .find(|k| k.value.as_deref().map(str::trim) == Some(name))
        .map_or(t.location.line_span, |k| k.span);
    let path = n.path.as_str();
    if t.status != crate::model::TaskStatus::Open {
        return Some(diag(
            Code::StatusOnClosedTask,
            path,
            Some(n),
            Some(span),
            format!("the task is closed, so its status `{name}` is ignored"),
        ));
    }
    crate::model::defined_status(statuses, name)
        .is_none()
        .then(|| {
            diag(
                Code::UnknownStatus,
                path,
                Some(n),
                Some(span),
                if statuses.is_empty() {
                    format!("the vault defines no statuses; `{name}` is shown as written")
                } else {
                    format!(
                        "`{name}` is not one of the vault's statuses ({}); it is shown as written",
                        statuses.join(", ")
                    )
                },
            )
        })
}

/// A project `status:` R-3.1.67 does not know: a string none of the four, or a value that is no
/// string at all (`status: 1`, `status: [done]`), which counts as active too.
fn lint_project_status(projects: &Projects, n: &ParsedNote, out: &mut Vec<Diagnostic>) {
    if projects.by_note(&n.path).is_none() {
        return;
    }
    let Some(front) = n.frontmatter.as_ref() else {
        return;
    };
    let written = match front.fields.get("status") {
        None | Some(serde_json::Value::Null) => return,
        Some(serde_json::Value::String(v)) => {
            if crate::project::ProjectStatus::read(Some(v)).is_some() {
                return;
            }
            v.clone()
        }
        Some(other) => other.to_string(),
    };
    out.push(diag(
        Code::InvalidProjectStatus,
        n.path.as_str(),
        Some(n),
        front.key_entry("status").map(|e| e.span),
        format!(
            "`status: {written}` is not active, paused, done or archived; the project counts as active"
        ),
    ));
}

fn lint_tasks(projects: &Projects, statuses: &[String], n: &ParsedNote, out: &mut Vec<Diagnostic>) {
    let path = n.path.as_str();
    let src = n.source();
    for t in &n.tasks {
        out.extend(lint_status(statuses, n, t));
        let line_span = t.location.line_span;
        for w in malformed(t) {
            out.push(diag(
                Code::MalformedToken,
                path,
                Some(n),
                Some(line_span),
                format!("`{w}` looks like a token but is not one"),
            ));
        }
        for e in t.invalid_tokens() {
            let span = t
                .tokens
                .iter()
                .find(|k| k.key == e.key && k.value.clone().unwrap_or_default() == e.value)
                .map_or(line_span, |k| k.span);
            let code = if is_date_key(&e.key) {
                Code::InvalidDate
            } else {
                Code::InvalidTokenValue
            };
            out.push(diag(code, path, Some(n), Some(span), e.to_string()));
        }
        for k in t
            .tokens
            .iter()
            .filter(|k| KnownKey::key_takes_times(&k.key))
        {
            if let Some(v) = k.value.as_deref()
                && v.parse::<crate::model::DateValue>()
                    .is_ok_and(|d| d.is_floating_time())
            {
                out.push(diag(
                    Code::FloatingTime,
                    path,
                    Some(n),
                    Some(k.span),
                    format!(
                        "`@{}({v})` has no time zone, so it shows as {} wherever it is read; times the app, CLI and MCP write are in UTC",
                        k.key,
                        &v[11..]
                    ),
                ));
            }
        }
        for k in t.tokens_with(KnownKey::Every.as_str()) {
            if let Some(v) = k.value.as_deref().filter(|v| !v.trim().is_empty())
                && let Err(e) = v.parse::<Rule>()
            {
                out.push(diag(
                    Code::InvalidRecurrence,
                    path,
                    Some(n),
                    Some(k.span),
                    e.to_string(),
                ));
            }
        }
        if let Some((k, v)) = t.project_token()
            && projects.by_key(v).is_none()
        {
            out.push(diag(
                Code::UnknownProject,
                path,
                Some(n),
                Some(k.span),
                format!("no project has the key `{v}`"),
            ));
        }
        let line = &src[line_span.range()];
        if parse_task_line(line).is_some_and(|p| render_task_line(&p) != line) {
            out.push(diag(
                Code::NonCanonicalTask,
                path,
                Some(n),
                Some(line_span),
                "the task line is not in canonical form".to_owned(),
            ));
        }
    }
}

/// Path rules over every file and note (R-3.1.1 to R-3.1.3).
fn lint_paths(set: &NoteSet<'_>, files: &[String], out: &mut Vec<Diagnostic>) {
    let mut valid: Vec<VaultPath> = set.notes().iter().map(|n| n.path.clone()).collect();
    for f in files {
        match VaultPath::new(f) {
            Err(e) => out.push(diag(Code::UnportablePath, f, None, None, e.to_string())),
            Ok(p) => {
                if p.as_str() != f {
                    out.push(diag(
                        Code::PathNotNfc,
                        f,
                        None,
                        None,
                        "the path is not in Unicode NFC".to_owned(),
                    ));
                }
                valid.push(p);
            }
        }
    }
    for group in find_case_collisions(&valid) {
        for p in group.iter().skip(1) {
            out.push(diag(
                Code::CaseCollision,
                p.as_str(),
                None,
                None,
                format!("differs from `{}` only in letter case", group[0]),
            ));
        }
    }
}

/// Checks the vault (R-3.1.54, R-3.1.55). `files` lists every file path in the vault as found on
/// disk, notes included (used for path rules and links to attachments); pass `&[]` to skip those
/// checks. Diagnostics are ordered by path, line and code.
#[must_use]
pub fn lint(set: &NoteSet<'_>, files: &[String]) -> Vec<Diagnostic> {
    let stripped = without_template_tasks(set, None);
    let stripped_set;
    let tasks_set = match &stripped {
        Some(notes) => {
            stripped_set = NoteSet::new(notes, set.inbox().clone());
            &stripped_set
        }
        None => set,
    };
    let mut out = lint_inner(tasks_set, files, &crate::vault::default_statuses());
    procedures::lint_procedures(set, None, &mut out);
    sort(&mut out);
    out
}

/// The notes of `set` with the templates' and procedures' tasks taken out (R-3.1.75, R-3.1.77:
/// their tasks are no tasks), when any note is one; the one set [`lint`], [`lint_vault`] and
/// [`fix`] read.
fn without_template_tasks(
    set: &NoteSet<'_>,
    templates: Option<&VaultPath>,
) -> Option<Vec<ParsedNote>> {
    let hides = |n: &ParsedNote| hides_tasks(templates, n);
    set.notes().iter().any(|n| hides(n)).then(|| {
        set.notes()
            .iter()
            .map(|n| {
                let mut note = (*n).clone();
                if hides(n) {
                    note.tasks.clear();
                }
                note
            })
            .collect()
    })
}

/// [`lint`], plus `unused-attachment` for every file under the `attachments` folder (the
/// vault's `attachments` setting) that no link in a note resolves to (R-3.1.59): information
/// only, so it never makes a vault unclean. `statuses` are the vault's (`config.toml`,
/// R-3.1.65), which `@status` names are checked against; [`lint`] uses the defaults.
#[must_use]
///
/// Notes in `templates` (the vault's templates folder, R-3.1.75) are templates: their tasks are
/// no tasks, so none of the task checks (tokens, statuses, ids, recurrence, blockers) look at
/// them, and a link with a `{{…}}` variable in it is not broken; their other links are checked.
pub fn lint_vault(
    set: &NoteSet<'_>,
    files: &[String],
    attachments: &VaultPath,
    statuses: &[String],
    templates: Option<&VaultPath>,
) -> Vec<Diagnostic> {
    let stripped = without_template_tasks(set, templates);
    let mut procedure_diagnostics = Vec::new();
    procedures::lint_procedures(set, templates, &mut procedure_diagnostics);
    let without_template_tasks;
    let set = match &stripped {
        Some(notes) => {
            without_template_tasks = NoteSet::new(notes, set.inbox().clone());
            &without_template_tasks
        }
        None => set,
    };
    let mut out = lint_inner(set, files, statuses);
    out.extend(procedure_diagnostics);
    out.retain(|d| {
        let variable_link = matches!(d.code, Code::BrokenLink | Code::BrokenHeadingLink)
            && VaultPath::new(&d.path).is_ok_and(|p| {
                set.get(&p).is_some_and(|n| hides_tasks(templates, n))
                    && set.get(&p).zip(d.span).is_some_and(|(n, span)| {
                        n.source()
                            .get(span.start..span.end)
                            .is_some_and(|t| t.contains("{{"))
                    })
            });
        !variable_link
    });
    let table = file_table(files);
    let prefix = format!("{}/", attachments.case_key());
    let mut used = HashSet::new();
    for n in set.notes() {
        for link in &n.links {
            if set.resolve_link(&n.path, link).is_none()
                && let Some(f) = table.resolve(&n.path, link)
            {
                used.insert(f);
            }
        }
    }
    for f in table.paths() {
        if f.case_key().starts_with(&prefix) && !used.contains(f) {
            out.push(diag(
                Code::UnusedAttachment,
                f.as_str(),
                None,
                None,
                "no note links to this attachment".to_owned(),
            ));
        }
    }
    sort(&mut out);
    out
}

/// The vault's settings (R-3.1.74): `daily-note-pattern` when `daily_note` names no note. The
/// config is read leniently for this key, so a vault with a bad pattern still opens; this is
/// where it is reported.
#[must_use]
pub fn lint_config(config: &VaultConfig) -> Vec<Diagnostic> {
    // Whether a pattern names a note does not depend on the day.
    match config.daily_note_path(jiff::civil::date(2026, 1, 1)) {
        Ok(_) => Vec::new(),
        Err(e) => vec![diag(
            Code::DailyNotePattern,
            CONFIG_PATH,
            None,
            None,
            e.to_string(),
        )],
    }
}

fn sort(out: &mut Vec<Diagnostic>) {
    out.sort_by(|a, b| (&a.path, a.line, a.code).cmp(&(&b.path, b.line, b.code)));
    out.dedup();
}

/// The files of a listing that links resolve to ([`FileTable`] keeps only attachments).
fn file_table(files: &[String]) -> FileTable {
    let paths: Vec<VaultPath> = files
        .iter()
        .filter_map(|f| VaultPath::new(f).ok())
        .collect();
    FileTable::new(&paths)
}

fn lint_inner(set: &NoteSet<'_>, files: &[String], statuses: &[String]) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let table = (!files.is_empty()).then(|| file_table(files));
    let projects = set.projects();
    let moves = project_moves(set);
    for n in set.notes() {
        let path = n.path.as_str();
        if let Some(e) = n.frontmatter.as_ref().and_then(|f| f.error.as_ref()) {
            out.push(diag(
                Code::InvalidFrontmatter,
                path,
                Some(n),
                n.frontmatter.as_ref().map(|f| f.span),
                e.clone(),
            ));
        }
        lint_tasks(projects, statuses, n, &mut out);
        lint_project_status(projects, n, &mut out);
        lint_project_notes(&moves, n, &mut out);
        lint_links(set, table.as_ref(), n, &mut out);
        if path == "AGENTS.md" && guide_block(n.source()) == GuideBlock::Missing {
            out.push(diag(
                Code::AgentsMdUnmanaged,
                path,
                None,
                None,
                "AGENTS.md has no `<!-- allmend:start -->` … `<!-- allmend:end -->` block, so \
                 Allmend does not keep its guide up to date here; `allmend help agents` prints \
                 the current guide"
                    .to_owned(),
            ));
        }
        for l in n.lines() {
            if is_conflict_callout(&n.source()[l.start..l.content_end]) {
                out.push(diag(
                    Code::ConflictCallout,
                    path,
                    Some(n),
                    Some(Span::new(l.start, l.content_end)),
                    "an unresolved sync conflict".to_owned(),
                ));
            }
        }
    }
    let duplicates = find_duplicate_ids(set.notes().iter().copied());
    let marked = if duplicates.is_empty() {
        HashMap::new()
    } else {
        marked_sides(set)
    };
    for d in duplicates {
        let occurrences = one_version_each(&marked, &d.occurrences);
        for o in occurrences.iter().skip(1) {
            let n = set.get(&o.path);
            out.push(diag(
                Code::DuplicateId,
                o.path.as_str(),
                n,
                Some(o.span),
                format!("`{}` is already used by `{}`", d.id, occurrences[0].path),
            ));
        }
    }
    for (n, i) in missing_instances(set) {
        out.push(diag(
            Code::MissingNextInstance,
            n.path.as_str(),
            Some(n),
            Some(n.tasks[i].location.line_span),
            "the recurring task has no next instance".to_owned(),
        ));
    }
    for issue in set.project_issues() {
        match issue {
            ProjectIssue::DuplicateKey {
                key,
                kept,
                duplicate,
            } => {
                out.push(diag(
                    Code::DuplicateProjectKey,
                    duplicate.as_str(),
                    None,
                    None,
                    format!("the key `{key}` is already used by `{kept}`"),
                ));
            }
            ProjectIssue::InvalidKey { note, key } => {
                out.push(diag(
                    Code::InvalidProjectKey,
                    note.as_str(),
                    None,
                    None,
                    format!("`{key}` cannot be used as a project key"),
                ));
            }
        }
    }
    blockers::lint_blockers(set, &mut out);
    lint_paths(set, files, &mut out);
    out
}

/// `single-note-project` (R-3.1.36, R-3.1.55). There is no projects folder, so no note is
/// outside a project by where it is (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
fn lint_project_notes(moves: &[ProjectMove], n: &ParsedNote, out: &mut Vec<Diagnostic>) {
    if Projects::is_single_note_project(&n.note()) {
        // What `lint --fix` will do, from the same plan the fix follows.
        let to = moves.iter().find(|m| m.from == n.path).map_or_else(
            || "it can't be moved automatically".to_owned(),
            |m| format!("`lint --fix` moves it to `{}`", m.to),
        );
        out.push(diag(
            Code::SingleNoteProject,
            n.path.as_str(),
            None,
            None,
            format!("only folders are projects now; {to}"),
        ));
    }
}

/// Where `lint --fix` moves a single-note project (R-3.1.56): `<folder>/<Name>/index.md` in the
/// folder it is in, `Name` its file name (its title for an `index.md`) made portable, and the key it had, which
/// is written into it when it has none so `@project(key)` tokens keep resolving.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMove {
    /// The note.
    pub from: VaultPath,
    /// Its new path.
    pub to: VaultPath,
    /// The `key:` to write first (the key generated from its title), when it has none and no
    /// project has that key.
    pub key: Option<String>,
}

/// Where one single-note project would move, or `None` when the target folder is taken or its
/// name cannot name a folder.
fn move_target(set: &NoteSet<'_>, n: &ParsedNote) -> Option<(String, VaultPath)> {
    let stem = n
        .path
        .file_name()
        .strip_suffix(".md")
        .unwrap_or(n.path.file_name());
    let name = if stem.eq_ignore_ascii_case("index") {
        n.title.as_str()
    } else {
        stem
    };
    let name = crate::ops::portable_stem(name)?;
    let folder = match n.path.parent() {
        Some(parent) => parent.join(&name).ok()?,
        None => VaultPath::new(&name).ok()?,
    };
    if set.note_in_folder(&folder).is_some() {
        return None;
    }
    Some((name, folder.join("index.md").ok()?))
}

/// The single-note projects `lint --fix` moves (R-3.1.56), in path order, each to its own
/// folder. A note without `key:` gets the key the old rules gave it (R-3.1.38): its title's key,
/// numbered `-2`, `-3`, … in path order past the keys the folder projects and the other moved
/// notes hold, written into it unless its new folder gives that key anyway. No two moves get
/// the same key or folder.
#[must_use]
pub fn project_moves(set: &NoteSet<'_>) -> Vec<ProjectMove> {
    let singles: Vec<&ParsedNote> = set
        .notes()
        .iter()
        .copied()
        .filter(|n| Projects::is_single_note_project(&n.note()))
        .collect();
    let mut held: HashSet<String> = set
        .projects()
        .list
        .iter()
        .map(|p| p.key.as_str().to_owned())
        .collect();
    held.extend(
        singles
            .iter()
            .filter_map(|n| n.note().key.map(|k| k.trim().to_owned())),
    );
    let mut out: Vec<ProjectMove> = Vec::new();
    for n in singles {
        let Some((name, to)) = move_target(set, n) else {
            continue;
        };
        if out.iter().any(|o| o.to.case_key() == to.case_key()) {
            continue;
        }
        let key = if n.note().key.is_some() {
            None
        } else {
            let base = crate::project::key_from_title(&n.title);
            let mut key = base.clone();
            let mut k = 2;
            while held.contains(&key) {
                key = format!("{base}-{k}");
                k += 1;
            }
            held.insert(key.clone());
            (key != crate::project::key_from_title(&name)).then_some(key)
        };
        out.push(ProjectMove {
            from: n.path.clone(),
            to,
            key,
        });
    }
    out
}

/// The edits `allmend lint --fix` writes (R-3.1.56): duplicate ids repaired (R-3.1.30), missing
/// next instances generated (R-3.1.51), and every task line rewritten in canonical form
/// (R-3.1.26). Each task line is rewritten at most once, with all three applied; other lines are
/// untouched. Problems that need a person (broken links, invalid values, conflicts, paths) are
/// left alone. Next instances move their times in `zone`, the caller's (R-3.1.62). The tasks
/// of notes in `templates` (the vault's templates folder) and of procedures are no tasks
/// (R-3.1.75, R-3.1.77): their lines are never rewritten, and their ids never count as
/// duplicates. A run's decision done with its branch not added gets it added (R-3.1.80), its
/// relative dates counted from `today`. A note with git's markers (R-3.1.87) is never rewritten:
/// it is left for a person to choose a version (assumed 2026-12-03, not confirmed).
///
/// # Errors
/// Id exhaustion; a token edit that cannot be written.
pub fn fix(
    set: &NoteSet<'_>,
    templates: Option<&VaultPath>,
    today: Date,
    zone: &jiff::tz::TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let all = set;
    let stripped = without_template_tasks(set, templates);
    let stripped_set;
    let set = match &stripped {
        Some(notes) => {
            stripped_set = NoteSet::new(notes, set.inbox().clone());
            &stripped_set
        }
        None => set,
    };
    let repairs = plan_id_repairs(set.notes().iter().copied(), id_gen)?;
    let mut new_ids: BTreeMap<(VaultPath, usize), String> = BTreeMap::new();
    let mut changes = Changes::default();
    let mut ids = Ids::new(set, id_gen);
    for r in &repairs {
        for (c, e) in r.changes.iter().zip(&r.edits) {
            ids.reserve(&c.new);
            match c.owner {
                IdOwner::Task { index } => {
                    new_ids.insert((r.path.clone(), index), c.new.clone());
                }
                IdOwner::Note => changes.edit(&r.path, e.clone()),
            }
        }
    }
    let missing: HashSet<(VaultPath, usize)> = missing_instances(set)
        .into_iter()
        .map(|(n, i)| (n.path.clone(), i))
        .collect();
    for n in set.notes() {
        for (i, t) in n.tasks.iter().enumerate() {
            let span = t.location.line_span;
            let original = &n.source()[span.range()];
            let mut line = original.to_owned();
            if let Some(id) = new_ids.get(&(n.path.clone(), i)) {
                line = set_token_in_line(&line, KnownKey::Id.as_str(), Some(id))?;
            }
            if missing.contains(&(n.path.clone(), i))
                && let Some((with, next)) =
                    crate::ops::next_instance_step(&line, original, t, today, zone, &mut ids)?
            {
                line = with;
                changes.edit(&n.path, Edit::insert(span.start, format!("{next}\n")));
            }
            if let Some(p) = parse_task_line(&line) {
                line = render_task_line(&p);
            }
            if line != original {
                changes.edit(&n.path, Edit::replace(span, line));
            }
        }
    }
    let canonical = OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    };
    // Then every run whose decision was decided without its branch (ticked in an editor) is
    // continued (R-3.1.80), on the vault as the rewrites leave it, in the same outcome; a run
    // written in a template or a procedure is none, its lines left as they are.
    let midnight = jiff::civil::Time::midnight();
    let mut outcome = crate::ops::then(
        all,
        canonical,
        &|s, g| crate::ops::continue_pending(s, templates, today, midnight, g),
        id_gen,
    )?;
    // A note with git's markers is left for a person, as a conflict callout is: nothing in it
    // is rewritten until they choose a version (R-3.1.56, R-3.1.87; assumed 2026-12-03, not
    // confirmed).
    outcome
        .changes
        .retain(|c| all.get(c.path()).is_none_or(|n| !is_marked(n)));
    Ok(outcome)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests;
