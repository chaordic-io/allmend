// SPDX-License-Identifier: AGPL-3.0-or-later
//! Context packs (R-3.10.34, R-3.3.89; decision
//! 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links): what an agent is
//! handed with a task, put together by fixed rules over what the vault already has. A pack is
//! text and links: the task itself and the text bullets of its `Context:` list (R-3.1.72) as
//! text, its link bullets as links (with the words the person wrote after them), and what the
//! rules find (its blockers, its links, its project, its neighbours, ranked search for its words,
//! recent changes and the vault's rules for agents) as links with a reason. No note's content is
//! copied in: a link is to the whole note, and the agent opens the ones it needs. No model runs:
//! the result is the same for the same vault.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::api::{SearchRequest, SearchScope};
use super::file_ops::is_hidden;
use super::{ApiError, Session};
use crate::format::{ContextItem, ParsedNote};
use crate::history::ChangeFilter;
use crate::ids::TaskId;
use crate::index::{BacklinkTarget, LinkTarget};
use crate::model::fold::fold;
use crate::model::{LinkKind, TaskStatus};
use crate::ops::TaskRef;
use crate::paths::VaultPath;
use crate::query::TaskView as _;
use crate::vault::reads::{self, ReadKind};
use crate::vault::{GUIDE_END as GUIDE_END_MARKER, GUIDE_START as GUIDE_START_MARKER};

/// How far back "changed recently" looks, in days.
pub const CONTEXT_RECENT_DAYS: i64 = 7;
/// The most items a tier of found links lists (answers, the links to the task, project,
/// neighbours, related, recent): a count, not a size (decision
/// 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links). The task and its
/// `Context:` list, and what the task links to, are never capped.
pub const CONTEXT_TIER_CAP: usize = 10;
/// The note the vault's rules for agents are in (R-3.3.71).
const RULES_PATH: &str = "AGENTS.md";
/// The most words of the task's title searched for related notes and done tasks.
const SEARCH_WORDS: usize = 6;
/// The shortest word searched, in characters.
const SEARCH_WORD_CHARS: usize = 4;
/// The most hits taken per searched word.
const SEARCH_HITS: usize = 8;
/// How many of a note's newest changes are read to find who attached an item.
const ATTACHED_BY_LOOKBACK: usize = 30;

/// Where an item comes from, in rank order (R-3.10.34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextTier {
    /// The task itself: its line, description, subtasks, parent and project.
    Task,
    /// The task's `Context:` list (R-3.1.72), in written order.
    Attached,
    /// Its blockers, with their answers, and the notes those link to.
    Answers,
    /// What the task's line and description link to, and what links to the task.
    Linked,
    /// Its project: the overview, the decision notes and its done tasks with an Outcome.
    Project,
    /// Its parent, its siblings and the tasks it blocks.
    Neighbours,
    /// Notes and done tasks that ranked search finds for the task's words.
    Related,
    /// Changes in the last days to the task's note and to the notes listed.
    Recent,
    /// The vault's rules for agents: `AGENTS.md`, when it has rules outside Allmend's block.
    Rules,
}

impl ContextTier {
    /// The name MCP and the CLI give it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Attached => "attached",
            Self::Answers => "answers",
            Self::Linked => "linked",
            Self::Project => "project",
            Self::Neighbours => "neighbours",
            Self::Related => "related",
            Self::Recent => "recent",
            Self::Rules => "rules",
        }
    }

    /// The tier `name` names, `None` for none.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Task,
            Self::Attached,
            Self::Answers,
            Self::Linked,
            Self::Project,
            Self::Neighbours,
            Self::Related,
            Self::Recent,
            Self::Rules,
        ]
        .into_iter()
        .find(|t| t.name() == name)
    }

    /// Whether the tier lists found links, each tier at most [`CONTEXT_TIER_CAP`] of them.
    #[must_use]
    pub fn found(self) -> bool {
        !matches!(self, Self::Task | Self::Attached)
    }
}

/// What kind of thing an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextKind {
    /// Text the person wrote for the agent: a bullet of the `Context:` list without a link (or
    /// with one that names nothing), word for word.
    Text,
    /// A link to a note, or to a heading of one.
    Note,
    /// A task (the task itself as text; any other as a link with its title).
    Task,
    /// A link to a file that is not a note.
    File,
    /// A change from history, one line.
    Change,
}

/// Why an item is in the pack, for people (the app words it from its catalogue) and agents
/// ([`ContextReason::english`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ContextReason {
    /// The task itself.
    Task,
    /// Attached in the task's `Context:` list, by `by` when history says who wrote the bullet.
    Attached {
        /// The actor (`app`, `agent:claude`, `user:…`), or `None` when history doesn't say.
        by: Option<String>,
    },
    /// A blocker of the task, with its answer.
    Blocker,
    /// A note a blocker's answer links to.
    BlockerNote,
    /// The task's line or description links to it.
    Linked,
    /// It links to the task.
    LinksHere,
    /// The overview (`index.md`) of the task's project.
    ProjectOverview {
        /// The project's title.
        project: String,
    },
    /// A decision note of the task's project.
    ProjectDecision {
        /// The project's title.
        project: String,
    },
    /// A done task of the project with an Outcome.
    ProjectOutcome {
        /// The project's title.
        project: String,
    },
    /// The task's parent.
    Parent,
    /// A sibling of the task (the parent's other subtask).
    Sibling,
    /// A task that waits on this one.
    Waiting,
    /// Agents read it through Allmend while working on `tasks` similar tasks that were then
    /// completed (R-3.3.97).
    ReadBySimilar {
        /// How many such tasks.
        tasks: usize,
    },
    /// Ranked search found the task's words in it.
    Matches {
        /// The words, in the order searched.
        words: Vec<String>,
    },
    /// A recent change.
    Changed,
    /// The vault's rules for agents.
    Rules,
}

impl ContextReason {
    /// The reason in English, as MCP and the CLI give it.
    #[must_use]
    pub fn english(&self) -> String {
        match self {
            Self::Task => "the task itself".to_owned(),
            Self::Attached { by: Some(by) } => format!("attached by {by}"),
            Self::Attached { by: None } => "attached to the task".to_owned(),
            Self::Blocker => "a blocker, with its answer".to_owned(),
            Self::BlockerNote => "linked from a blocker's answer".to_owned(),
            Self::Linked => "linked from the task".to_owned(),
            Self::LinksHere => "links to the task".to_owned(),
            Self::ProjectOverview { project } => format!("the overview of {project}"),
            Self::ProjectDecision { project } => format!("a decision in {project}"),
            Self::ProjectOutcome { project } => format!("an Outcome in {project}"),
            Self::Parent => "the task's parent".to_owned(),
            Self::Sibling => "in the same parent task".to_owned(),
            Self::Waiting => "waits on this task".to_owned(),
            Self::ReadBySimilar { tasks: 1 } => "read by agents on 1 similar task".to_owned(),
            Self::ReadBySimilar { tasks } => format!("read by agents on {tasks} similar tasks"),
            Self::Matches { words } => format!(
                "matches {}",
                words
                    .iter()
                    .map(|w| format!("'{w}'"))
                    .collect::<Vec<_>>()
                    .join(" and ")
            ),
            Self::Changed => "changed recently".to_owned(),
            Self::Rules => "your rules for agents".to_owned(),
        }
    }
}

/// What a pack is asked for (R-3.3.89); every field may be left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextOptions {
    /// The tiers to give by name; `None` gives every one. The task itself is always given. The
    /// app's detail panel reads only `attached`, so it never runs search or reads history for
    /// the list it shows.
    pub include: Option<Vec<String>>,
    /// Found items to leave out (what the person removed in "Give this to an agent"): notes by
    /// path (`Venue.md`), sections as `path#heading`, tasks by id, a task without an id as
    /// `path:line` (`Inbox.md:12`); a path names the note (and its changes), not the tasks in
    /// it. The task itself and its `Context:` list are never left out: a bullet is taken off
    /// the list instead.
    pub exclude: Vec<String>,
}

/// One item of a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextEntry {
    /// What it is.
    pub kind: ContextKind,
    /// The note or file it links to (a task's note, a change's file; a text bullet's note).
    pub path: VaultPath,
    /// A task's line, 1-based; a text bullet's line.
    pub line: Option<u32>,
    /// A task's `@id`; a change's id.
    pub id: Option<String>,
    /// A heading the link names, when the note has it.
    pub heading: Option<String>,
    /// The note's or task's title, the file's name, the change in a few words; a text bullet's
    /// text.
    pub title: String,
    /// Why it is here.
    pub reason: ContextReason,
    /// Where it comes from.
    pub tier: ContextTier,
    /// What the pack gives as text, never another note's content: the task itself as written;
    /// a text bullet word for word; the words after a link bullet's link (its "— why"); a
    /// task's Outcome (and a blocker's ticked options); a change's one line. Empty for a link.
    pub text: String,
    /// What `exclude` takes to name exactly this item (R-3.10.34): a task's id, else
    /// `path:line`; a section's `path#heading`; anything else its path. The CLI and the app give
    /// this name back as it is, so none of them rebuilds the rule.
    pub name: String,
}

impl ContextEntry {
    /// What `exclude` names it by (R-3.10.34): a task only by its id, or by `path:line` when it
    /// has none, so naming one task never names its note or the other tasks in it; anything
    /// else by its path (with the heading after `#` for a section).
    fn names(&self) -> Vec<String> {
        if matches!(self.kind, ContextKind::Task | ContextKind::Text) {
            return vec![match &self.id {
                Some(id) => id.clone(),
                None => task_name(&self.path, self.line.unwrap_or(0)),
            }];
        }
        let mut out = vec![self.path.as_str().to_owned()];
        if let Some(h) = &self.heading {
            out.push(format!("{}#{h}", self.path));
        }
        out
    }

    /// The key a found item is listed once by: what it links to.
    fn key(&self) -> String {
        match (self.kind, &self.id) {
            (ContextKind::Task, Some(id)) => format!("t:{id}"),
            (ContextKind::Task | ContextKind::Text, None) => {
                format!("l:{}:{}", self.path, self.line.unwrap_or(0))
            }
            (ContextKind::Change, Some(id)) => format!("c:{id}"),
            _ => format!(
                "p:{}#{}",
                self.path,
                self.heading.as_deref().unwrap_or_default()
            ),
        }
    }
}

/// The task a pack is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextTask {
    /// Its `@id`, if any.
    pub id: Option<TaskId>,
    /// Its note.
    pub path: VaultPath,
    /// Its line, 1-based.
    pub line: u32,
    /// Its title.
    pub title: String,
}

/// A context pack (R-3.10.34): the task itself first, then its `Context:` list, then the found
/// links, in rank order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextPack {
    /// The task.
    pub task: ContextTask,
    /// The items, in rank order.
    pub items: Vec<ContextEntry>,
}

/// What `exclude` names a task without an `@id` by (R-3.10.34): its note's path and its 1-based
/// line, `Inbox.md:12`.
fn task_name(path: &VaultPath, line: u32) -> String {
    format!("{path}:{line}")
}

/// The last line of task `index`'s item: its line, its description and its subtasks' items.
fn item_last_line(note: &ParsedNote, index: usize) -> u32 {
    let t = &note.tasks[index];
    let own = t
        .description
        .last()
        .map_or(t.location.line, |d| d.line)
        .max(t.location.line);
    t.subtasks
        .iter()
        .map(|&s| item_last_line(note, s))
        .fold(own, u32::max)
}

/// Task `index`'s item as written: its line through its last subtask's, line breaks as `\n`.
fn task_text(note: &ParsedNote, index: usize) -> String {
    let src = note.source();
    let first = note.tasks[index].location.line;
    let last = item_last_line(note, index);
    let mut out = String::new();
    for n in first..=last {
        if let Some(l) = note.line(n) {
            out.push_str(&src[l.start..l.content_end]);
            out.push('\n');
        }
    }
    out
}

/// `AGENTS.md`'s text outside Allmend's managed block (R-3.3.71): the user's own rules.
fn user_rules(text: &str) -> String {
    let Some(start) = text.find(GUIDE_START_MARKER) else {
        return text.trim().to_owned();
    };
    let Some(end) = text[start..].find(GUIDE_END_MARKER) else {
        return text[..start].trim().to_owned();
    };
    let after = &text[start + end + GUIDE_END_MARKER.len()..];
    format!("{}\n{}", text[..start].trim(), after.trim())
        .trim()
        .to_owned()
}

/// The words a link bullet has after its link (R-3.1.72's "— why"), without the dash, colon or
/// spaces that set them off; empty when it has none.
fn bullet_why(note: &ParsedNote, item: &ContextItem) -> String {
    let Some(link) = &item.link else {
        return String::new();
    };
    let end = item.span.end.min(note.source().len());
    let start = link.span.end.min(end);
    note.source()[start..end]
        .trim()
        .trim_start_matches(['—', '–', '-', ':'])
        .trim()
        .to_owned()
}

/// The words of a title that are searched for related items: words of at least
/// [`SEARCH_WORD_CHARS`] letters or digits (R-3.10.34; runs of letters and digits, as search
/// splits text, R-3.2.29), each once (case folded), at most [`SEARCH_WORDS`], in written order.
/// The `#`, brackets and token syntax around a word are no part of it: a tag's name `#events`
/// is the word `events`, a year `2027` a word too.
fn title_words(title: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= SEARCH_WORD_CHARS)
        .filter(|w| seen.insert(w.to_lowercase()))
        .take(SEARCH_WORDS)
        .map(str::to_owned)
        .collect()
}

/// The items while a pack is put together, in rank order: the task and each bullet of its list
/// once each, every found link once and at most [`CONTEXT_TIER_CAP`] per tier.
#[derive(Default)]
struct Candidates {
    list: Vec<ContextEntry>,
    keys: HashSet<String>,
    per_tier: BTreeMap<ContextTier, usize>,
}

impl Candidates {
    /// Adds the task or a bullet of its list: always, and what it links to is not found again.
    fn push_own(&mut self, entry: ContextEntry) {
        self.keys.insert(entry.key());
        self.list.push(entry);
    }

    /// Adds a found link unless it is listed already or its tier is full. `AGENTS.md` is only
    /// ever the rules: its managed block is the guide, which an agent has. What the task's line
    /// and description link to is the person's own and not capped.
    fn push(&mut self, entry: ContextEntry) {
        if entry.path.as_str() == RULES_PATH && entry.tier != ContextTier::Rules {
            return;
        }
        let capped = entry.tier.found() && entry.reason != ContextReason::Linked;
        if capped && self.per_tier.get(&entry.tier).copied().unwrap_or(0) >= CONTEXT_TIER_CAP {
            return;
        }
        if self.keys.insert(entry.key()) {
            if capped {
                *self.per_tier.entry(entry.tier).or_default() += 1;
            }
            self.list.push(entry);
        }
    }
}

impl Session {
    /// The context pack of the task at `address` (R-3.10.34), as [`Session::task_context`].
    ///
    /// # Errors
    /// `notFound` for a task that names nothing; `invalid` for an unknown tier.
    pub fn get_task_context(
        &self,
        address: &super::api::TaskAddress,
        options: &ContextOptions,
    ) -> Result<ContextPack, ApiError> {
        let at = self.locate(address)?;
        self.task_context(&at, options)
    }

    /// The context pack of task `at` (R-3.10.34): the task itself as text; each bullet of its
    /// `Context:` list in order, a text bullet word for word and a link bullet as its link with
    /// the words after it; then the found links tier by tier in rank order, each once and at
    /// most [`CONTEXT_TIER_CAP`] per tier, only the tiers `include` names when it names some,
    /// those `exclude` names left out after the cap (so the pack an agent gets is the one the
    /// person saw, less what they removed). The same vault and options give the same pack.
    ///
    /// # Errors
    /// As [`Session::get_task_context`].
    pub fn task_context(
        &self,
        at: &TaskRef,
        options: &ContextOptions,
    ) -> Result<ContextPack, ApiError> {
        let note = self
            .notes
            .get(&at.path)
            .ok_or_else(|| ApiError::not_found(format!("no note `{}`", at.path)))?;
        let task = note
            .tasks
            .get(at.index)
            .ok_or_else(|| ApiError::not_found("the task is gone"))?;
        let tiers: Option<HashSet<ContextTier>> = match &options.include {
            None => None,
            Some(names) => Some(
                names
                    .iter()
                    .map(|n| {
                        ContextTier::from_name(n).ok_or_else(|| {
                            ApiError::invalid(format!(
                                "`{n}` is no tier: attached, answers, linked, project, neighbours, related, recent, rules"
                            ))
                            .with_field("include")
                        })
                    })
                    .collect::<Result<_, _>>()?,
            ),
        };
        let wanted = |t: ContextTier| tiers.as_ref().is_none_or(|s| s.contains(&t));
        let mut c = Candidates::default();
        c.push_own(self.own_entry(note, at.index));
        if wanted(ContextTier::Attached) {
            self.attached(&mut c, note, at);
        }
        if wanted(ContextTier::Answers) {
            self.blocker_answers(&mut c, at);
        }
        if wanted(ContextTier::Linked) {
            self.linked(&mut c, note, at);
        }
        if wanted(ContextTier::Project) {
            self.project_items(&mut c, at);
        }
        if wanted(ContextTier::Neighbours) {
            self.neighbours(&mut c, note, at);
        }
        if wanted(ContextTier::Related) {
            self.read_by_similar(&mut c, at);
            self.related(&mut c, note, at, &task.title);
        }
        if wanted(ContextTier::Recent) {
            self.recent(&mut c, at);
        }
        if wanted(ContextTier::Rules)
            && let Some(r) = self.rules()
        {
            c.push(r);
        }
        // Each name as given; a task id may also be given as `@t-…`. A path that starts with
        // `@` (`@Inbox/Venue.md`) is only ever its path.
        let excluded: HashSet<String> = options
            .exclude
            .iter()
            .map(|s| {
                let s = s.trim();
                match s.strip_prefix('@') {
                    Some(id) if TaskId::parse(id).is_ok() => id.to_owned(),
                    _ => s.to_owned(),
                }
            })
            .collect();
        let items = c
            .list
            .into_iter()
            .filter(|e| !e.tier.found() || !e.names().iter().any(|n| excluded.contains(n)))
            .collect();
        Ok(ContextPack {
            task: task_of(note, at),
            items,
        })
    }

    /// The task itself as an item: its item as written, after lines naming its parent, its
    /// project and its note.
    fn own_entry(&self, note: &ParsedNote, index: usize) -> ContextEntry {
        let t = &note.tasks[index];
        let mut text = String::new();
        if let Some(p) = t.parent.and_then(|p| note.tasks.get(p)) {
            let _ = writeln!(text, "Parent task: {}", p.title);
        }
        if let Some((_, title)) = self
            .index
            .task(&note.path, index)
            .and_then(|r| r.project_brief())
        {
            let _ = writeln!(text, "Project: {title}");
        }
        let _ = writeln!(text, "In: {}\n", note.path);
        text.push_str(&task_text(note, index));
        entry(
            ContextKind::Task,
            note.path.clone(),
            Some(t.location.line),
            t.id().map(|i| i.to_string()),
            None,
            t.title.clone(),
            ContextReason::Task,
            ContextTier::Task,
            text,
        )
    }

    /// Task `index` of `note` as a link: its title, and as text its Outcome when it has one
    /// (a short fact that is text already).
    fn task_link(
        note: &ParsedNote,
        index: usize,
        tier: ContextTier,
        reason: ContextReason,
    ) -> ContextEntry {
        let t = &note.tasks[index];
        let text = note
            .outcome(index)
            .filter(|o| !o.text.is_empty())
            .map_or_default(|o| format!("Outcome: {}", o.text));
        entry(
            ContextKind::Task,
            note.path.clone(),
            Some(t.location.line),
            t.id().map(|i| i.to_string()),
            None,
            t.title.clone(),
            reason,
            tier,
            text,
        )
    }

    /// A resolved link target as a link, `None` for one that isn't there (or is hidden).
    fn target_entry(
        &self,
        target: &LinkTarget,
        heading: Option<&str>,
        tier: ContextTier,
        reason: ContextReason,
    ) -> Option<ContextEntry> {
        match target {
            LinkTarget::Note(p) => self.note_entry(p, heading, tier, reason),
            LinkTarget::Task(p, i) => {
                let note = self.notes.get(p)?;
                note.tasks.get(*i)?;
                Some(Self::task_link(note, *i, tier, reason))
            }
            LinkTarget::File(p) => (!is_hidden(p)).then(|| {
                entry(
                    ContextKind::File,
                    p.clone(),
                    None,
                    None,
                    None,
                    p.file_name().to_owned(),
                    reason,
                    tier,
                    String::new(),
                )
            }),
        }
    }

    /// A note (or a heading of it, when the link named one it has) as a link.
    fn note_entry(
        &self,
        path: &VaultPath,
        heading: Option<&str>,
        tier: ContextTier,
        reason: ContextReason,
    ) -> Option<ContextEntry> {
        if is_hidden(path) {
            return None;
        }
        let note = self.notes.get(path)?;
        let heading = heading.filter(|h| note.has_heading(h)).map(str::to_owned);
        Some(entry(
            ContextKind::Note,
            path.clone(),
            None,
            None,
            heading,
            note.title.clone(),
            reason,
            tier,
            String::new(),
        ))
    }

    /// The task's `Context:` list (R-3.1.72), in written order, each bullet once with who wrote
    /// it: a link that resolves as that link with the words after it; any other bullet (no
    /// link, a link that names nothing or something hidden) as its text, word for word.
    fn attached(&self, c: &mut Candidates, note: &ParsedNote, at: &TaskRef) {
        let Some(list) = note.context(at.index) else {
            return;
        };
        let versions = self.attachment_versions(&at.path);
        for item in &list.items {
            let written = note.source()[item.span.range()].trim();
            let by = versions
                .iter()
                .find(|v| v.after.contains(written) && !v.before.contains(written))
                .map(|v| v.actor.clone());
            let reason = ContextReason::Attached { by };
            let link = item.link.as_ref().and_then(|link| {
                // A link to a file that is no note resolves too (R-3.1.59), as a `file` item.
                let target = self.resolve_link(
                    &at.path,
                    &crate::index::LinkRef {
                        kind: link.kind,
                        syntax: link.syntax,
                        target: link.target.clone(),
                    },
                )?;
                let mut e = self.target_entry(
                    &target,
                    link.heading.as_deref(),
                    ContextTier::Attached,
                    reason.clone(),
                )?;
                e.text = bullet_why(note, item);
                Some(e)
            });
            c.push_own(link.unwrap_or_else(|| {
                entry(
                    ContextKind::Text,
                    at.path.clone(),
                    Some(item.line),
                    None,
                    None,
                    item.entry.clone(),
                    reason,
                    ContextTier::Attached,
                    item.entry.clone(),
                )
            }));
        }
    }

    /// The note's last [`ATTACHED_BY_LOOKBACK`] changes, newest first, each as its actor and the
    /// trimmed lines of its version and of the version before it: read once per pack, so who
    /// attached each item (the actor of the newest change whose version has its line and whose
    /// version before it doesn't) is a lookup. Empty when history doesn't say.
    fn attachment_versions(&self, path: &VaultPath) -> Vec<AttachVersion> {
        let history = self.vault.history();
        let filter = ChangeFilter {
            path: Some(path.clone()),
            ..ChangeFilter::default()
        };
        let Ok(records) = history.list(&filter) else {
            return Vec::new();
        };
        let mut blobs: BTreeMap<crate::vault::ContentHash, std::rc::Rc<HashSet<String>>> =
            BTreeMap::new();
        let mut lines = |hash: Option<&crate::vault::ContentHash>| {
            let Some(h) = hash else {
                return std::rc::Rc::new(HashSet::new());
            };
            blobs
                .entry(*h)
                .or_insert_with(|| {
                    std::rc::Rc::new(history.blob(h).ok().flatten().map_or_default(|b| {
                        String::from_utf8_lossy(&b)
                            .lines()
                            .map(|l| l.trim().to_owned())
                            .collect()
                    }))
                })
                .clone()
        };
        records
            .iter()
            .rev()
            .filter(|r| r.path == *path)
            .take(ATTACHED_BY_LOOKBACK)
            .map(|r| AttachVersion {
                actor: r.actor.to_string(),
                after: lines(r.after.as_ref()),
                before: lines(r.before.as_ref()),
            })
            .collect()
    }

    /// Each blocker of the task that resolves, with its answer as text (its Outcome and its
    /// ticked options), then the notes its answer links to, as links (R-3.10.31).
    fn blocker_answers(&self, c: &mut Candidates, at: &TaskRef) {
        let Some(t) = self.index.task(&at.path, at.index) else {
            return;
        };
        for answer in self.answers(&t) {
            if let Some(b) = self.index.resolve_blocker(&answer.id)
                && let Some(note) = self.notes.get(b.note_path())
                && note.tasks.get(b.position()).is_some()
            {
                let mut e = Self::task_link(
                    note,
                    b.position(),
                    ContextTier::Answers,
                    ContextReason::Blocker,
                );
                for o in &answer.ticked {
                    if !e.text.is_empty() {
                        e.text.push('\n');
                    }
                    let _ = write!(e.text, "Chosen: {}", o.title);
                }
                c.push(e);
            }
            for n in &answer.notes {
                if let Some(e) = self.note_entry(
                    &n.path,
                    None,
                    ContextTier::Answers,
                    ContextReason::BlockerNote,
                ) {
                    c.push(e);
                }
            }
        }
    }

    /// What the task's line and description link to (outside its `Context:` list, which is
    /// attached), then what links to the task.
    fn linked(&self, c: &mut Candidates, note: &ParsedNote, at: &TaskRef) {
        let task = &note.tasks[at.index];
        let list = note.context(at.index).map(|c| c.line..=c.last_line);
        let mut spans = vec![task.location.line_span];
        spans.extend(
            task.description
                .iter()
                .filter(|d| list.as_ref().is_none_or(|r| !r.contains(&d.line)))
                .map(|d| d.span),
        );
        for l in self.index.links_from(&at.path) {
            if l.kind == LinkKind::External || !spans.iter().any(|s| s.contains(l.span)) {
                continue;
            }
            // The index knows notes and tasks only; a link to a file resolves through the
            // session's files (R-3.1.59), as a `file` item.
            let file = || {
                let link = note.links.iter().find(|x| x.span == l.span)?;
                self.resolve_file_link(
                    &at.path,
                    &crate::index::LinkRef {
                        kind: link.kind,
                        syntax: link.syntax,
                        target: link.target.clone(),
                    },
                )
            };
            let Some(target) = l.resolved.clone().or_else(file) else {
                continue;
            };
            let target = &target;
            if matches!(target, LinkTarget::Task(p, i) if *p == at.path && *i == at.index) {
                continue;
            }
            if let Some(e) = self.target_entry(
                target,
                l.heading.as_deref(),
                ContextTier::Linked,
                ContextReason::Linked,
            ) {
                c.push(e);
            }
        }
        if let Some(id) = task.id() {
            for b in self.index.backlinks(&BacklinkTarget::Task(id)) {
                let item = match b.task {
                    Some(i) => self.notes.get(&b.source).and_then(|n| {
                        (i != at.index || b.source != at.path).then(|| {
                            Self::task_link(n, i, ContextTier::Linked, ContextReason::LinksHere)
                        })
                    }),
                    None => self.note_entry(
                        &b.source,
                        None,
                        ContextTier::Linked,
                        ContextReason::LinksHere,
                    ),
                };
                if let Some(e) = item {
                    c.push(e);
                }
            }
        }
    }

    /// The task's project: its overview (`index.md`), its decision notes (notes in its
    /// `decisions/` folder and those the Outcomes of its done tasks link to, §Q4 (a)) and those
    /// done tasks, newest first.
    fn project_items(&self, c: &mut Candidates, at: &TaskRef) {
        let Some(project) = self
            .index
            .task(&at.path, at.index)
            .and_then(|t| t.project().cloned())
        else {
            return;
        };
        let Some(p) = self
            .index
            .projects_resolved()
            .list
            .iter()
            .find(|p| p.note == project)
        else {
            return;
        };
        let title = p.title.clone();
        if let Some(e) = self.note_entry(
            &p.note,
            None,
            ContextTier::Project,
            ContextReason::ProjectOverview {
                project: title.clone(),
            },
        ) {
            c.push(e);
        }
        let decisions = format!("{}/decisions/", p.folder.as_str().trim_end_matches('/'));
        let decisions = decisions.trim_start_matches('/').to_owned();
        for path in self
            .notes
            .keys()
            .filter(|k| k.as_str().starts_with(&decisions))
        {
            if let Some(e) = self.note_entry(
                path,
                None,
                ContextTier::Project,
                ContextReason::ProjectDecision {
                    project: title.clone(),
                },
            ) {
                c.push(e);
            }
        }
        let folder = p.folder.clone();
        self.project_outcomes(c, at, &project, &title, &folder);
    }

    /// The project's done tasks with an Outcome, newest first (then path and line), each with
    /// the notes in the project its Outcome links to, which are its decision notes (§Q4 (a)).
    fn project_outcomes(
        &self,
        c: &mut Candidates,
        at: &TaskRef,
        project: &VaultPath,
        title: &str,
        folder: &VaultPath,
    ) {
        let title = title.to_owned();
        let in_folder = |path: &VaultPath| crate::project::is_inside(path, folder);
        let mut done: Vec<(Option<jiff::civil::Date>, VaultPath, usize)> = self
            .index
            .tasks()
            .filter(|t| t.project() == Some(project))
            .filter(|t| !(t.note_path() == &at.path && t.position() == at.index))
            .filter(|t| {
                self.notes.get(t.note_path()).is_some_and(|n| {
                    n.tasks
                        .get(t.position())
                        .is_some_and(|x| x.status == TaskStatus::Done)
                        && n.outcome(t.position()).is_some()
                })
            })
            .map(|t| (t.completed(), t.note_path().clone(), t.position()))
            .collect();
        done.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then(a.2.cmp(&b.2))
        });
        for (_, path, i) in done.into_iter().take(CONTEXT_TIER_CAP) {
            let Some(note) = self.notes.get(&path) else {
                continue;
            };
            c.push(Self::task_link(
                note,
                i,
                ContextTier::Project,
                ContextReason::ProjectOutcome {
                    project: title.clone(),
                },
            ));
            let Some(o) = note.outcome(i) else { continue };
            for l in self.index.links_from(&path) {
                if !o.span.contains(l.span) {
                    continue;
                }
                if let Some(LinkTarget::Note(n)) = &l.resolved
                    && in_folder(n)
                    && let Some(e) = self.note_entry(
                        n,
                        None,
                        ContextTier::Project,
                        ContextReason::ProjectDecision {
                            project: title.clone(),
                        },
                    )
                {
                    c.push(e);
                }
            }
        }
    }

    /// The task's parent, its siblings and the tasks waiting on it, by title.
    fn neighbours(&self, c: &mut Candidates, note: &ParsedNote, at: &TaskRef) {
        let task = &note.tasks[at.index];
        if let Some(p) = task.parent {
            c.push(Self::task_link(
                note,
                p,
                ContextTier::Neighbours,
                ContextReason::Parent,
            ));
            for &s in note.tasks[p]
                .subtasks
                .iter()
                .filter(|&&s| s != at.index)
                .take(CONTEXT_TIER_CAP)
            {
                c.push(Self::task_link(
                    note,
                    s,
                    ContextTier::Neighbours,
                    ContextReason::Sibling,
                ));
            }
        }
        let Some(t) = self.index.task(&at.path, at.index) else {
            return;
        };
        for w in t.blocks().into_iter().take(CONTEXT_TIER_CAP) {
            let Some(n) = self.notes.get(&w.path) else {
                continue;
            };
            if let Some(i) = n.tasks.iter().position(|x| x.location.line == w.line) {
                c.push(Self::task_link(
                    n,
                    i,
                    ContextTier::Neighbours,
                    ContextReason::Waiting,
                ));
            }
        }
    }

    /// The notes agents read through Allmend while working on tasks similar to `at` that were
    /// then completed (R-3.10.34's related tier, R-3.3.97): a similar task shares the task's
    /// project, a link or a tag. Ranked by how many such tasks read the note, then by path; the
    /// task's own note left out. The last 30 days of this device's read log.
    fn read_by_similar(&self, c: &mut Candidates, at: &TaskRef) {
        let Some(me) = self.index.task(&at.path, at.index) else {
            return;
        };
        let own = me.id().map(TaskId::as_str);
        let project = me.project();
        // Tags match in any letter case, as they do everywhere (R-3.2.8).
        let tags: HashSet<String> = me.tags().map(fold).collect();
        let links: HashSet<&str> = me.links().collect();
        let similar_to_me = |id: &str| -> bool {
            let Some(t) = TaskId::parse(id)
                .ok()
                .and_then(|id| self.index.task_by_id(&id))
            else {
                return false;
            };
            t.status() == TaskStatus::Done
                && (project.is_some() && t.project() == project
                    || t.tags().any(|x| tags.contains(&fold(x)))
                    || t.links().any(|x| links.contains(x)))
        };
        let now = self.vault.clock().now();
        let mut similar: BTreeMap<String, bool> = BTreeMap::new();
        let mut by_note: BTreeMap<VaultPath, HashSet<String>> = BTreeMap::new();
        for r in reads::recent(self.vault.fs().as_ref(), now) {
            let (ReadKind::Note, Some(task), Some(path)) = (r.kind, r.task, r.path) else {
                continue;
            };
            if Some(task.as_str()) == own {
                continue;
            }
            let Ok(path) = VaultPath::new(&path) else {
                continue;
            };
            if path == at.path {
                continue;
            }
            let yes = *similar
                .entry(task.clone())
                .or_insert_with(|| similar_to_me(&task));
            if yes {
                by_note.entry(path).or_default().insert(task);
            }
        }
        let mut ranked: Vec<(usize, VaultPath)> =
            by_note.into_iter().map(|(p, t)| (t.len(), p)).collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (tasks, path) in ranked {
            if let Some(e) = self.note_entry(
                &path,
                None,
                ContextTier::Related,
                ContextReason::ReadBySimilar { tasks },
            ) {
                c.push(e);
            }
        }
    }

    /// Notes and done tasks that ranked search finds for the task's title words (R-3.2.29), the
    /// task's own note and the task left out: done tasks with an Outcome first, then by the sum
    /// of their scores, path and line; each names the words it matched.
    fn related(&self, c: &mut Candidates, note: &ParsedNote, at: &TaskRef, title: &str) {
        struct Hit {
            words: Vec<String>,
            score: f32,
            path: VaultPath,
            line: Option<u32>,
        }
        let mut hits: BTreeMap<(VaultPath, Option<u32>), Hit> = BTreeMap::new();
        let own_line = note.tasks[at.index].location.line;
        for word in title_words(title) {
            let request = SearchRequest {
                text: word.clone(),
                kind: SearchScope::All,
                limit: Some(SEARCH_HITS),
                ..SearchRequest::default()
            };
            let Ok(result) = self.search(&request) else {
                continue;
            };
            for h in result.hits {
                let line = match &h.task {
                    Some(row) if row.status != TaskStatus::Done => continue,
                    Some(row) => Some(row.line),
                    None => None,
                };
                if h.path == at.path && (line.is_none() || line == Some(own_line)) {
                    continue;
                }
                let e = hits.entry((h.path.clone(), line)).or_insert_with(|| Hit {
                    words: Vec::new(),
                    score: 0.0,
                    path: h.path.clone(),
                    line,
                });
                if !e.words.contains(&word) {
                    e.words.push(word.clone());
                }
                e.score += h.score;
            }
        }
        let mut ranked: Vec<(bool, Hit)> = hits
            .into_values()
            .map(|h| {
                let outcome = h.line.is_some_and(|l| {
                    self.notes.get(&h.path).is_some_and(|n| {
                        n.tasks
                            .iter()
                            .position(|t| t.location.line == l)
                            .and_then(|i| n.outcome(i))
                            .is_some()
                    })
                });
                (outcome, h)
            })
            .collect();
        ranked.sort_by(|(oa, a), (ob, b)| {
            ob.cmp(oa)
                .then(b.score.total_cmp(&a.score))
                .then_with(|| a.path.cmp(&b.path))
                .then(a.line.cmp(&b.line))
        });
        for (_, h) in ranked {
            let reason = ContextReason::Matches { words: h.words };
            let item = match h.line {
                Some(l) => self.notes.get(&h.path).and_then(|n| {
                    n.tasks
                        .iter()
                        .position(|t| t.location.line == l)
                        .map(|i| Self::task_link(n, i, ContextTier::Related, reason))
                }),
                None => self.note_entry(&h.path, None, ContextTier::Related, reason),
            };
            if let Some(e) = item {
                c.push(e);
            }
        }
    }

    /// The changes of the last [`CONTEXT_RECENT_DAYS`] days to the task's note and the notes
    /// listed so far, newest first, one line each.
    fn recent(&self, c: &mut Candidates, at: &TaskRef) {
        let since = self
            .now_zoned()
            .timestamp()
            .checked_sub(jiff::SignedDuration::from_hours(24 * CONTEXT_RECENT_DAYS))
            .ok();
        let mut paths: Vec<VaultPath> = vec![at.path.clone()];
        for e in &c.list {
            if e.kind == ContextKind::Note && !paths.contains(&e.path) {
                paths.push(e.path.clone());
            }
        }
        let Ok(records) = self.vault.history().list(&ChangeFilter {
            since,
            ..ChangeFilter::default()
        }) else {
            return;
        };
        for r in records
            .iter()
            .rev()
            .filter(|r| paths.contains(&r.path) && r.path.as_str() != RULES_PATH)
        {
            let title = self
                .notes
                .get(&r.path)
                .map_or_else(|| r.path.as_str().to_owned(), |n| n.title.clone());
            let what = format!("{} changed {title}", r.actor);
            let text = format!(
                "{} {} ({}) at {}",
                r.actor,
                match r.op {
                    crate::history::ChangeOp::Create => "created",
                    crate::history::ChangeOp::Modify => "changed",
                    crate::history::ChangeOp::Delete => "deleted",
                    crate::history::ChangeOp::Rename => "renamed",
                },
                r.path,
                r.time.strftime("%Y-%m-%dT%H:%MZ")
            );
            c.push(entry(
                ContextKind::Change,
                r.path.clone(),
                None,
                Some(r.id.as_str().to_owned()),
                None,
                what,
                ContextReason::Changed,
                ContextTier::Recent,
                text,
            ));
        }
    }

    /// The vault's rules for agents as a link to `AGENTS.md`, when it has rules of the user's
    /// outside the managed block; `None` without any.
    fn rules(&self) -> Option<ContextEntry> {
        let path = VaultPath::new(RULES_PATH).ok()?;
        let note = self.notes.get(&path)?;
        if user_rules(note.source()).is_empty() {
            return None;
        }
        self.note_entry(&path, None, ContextTier::Rules, ContextReason::Rules)
    }
}

/// One change of a task's note, as [`Session::attachment_versions`] reads it.
struct AttachVersion {
    actor: String,
    after: std::rc::Rc<HashSet<String>>,
    before: std::rc::Rc<HashSet<String>>,
}

/// The task a pack is for.
fn task_of(note: &ParsedNote, at: &TaskRef) -> ContextTask {
    let t = &note.tasks[at.index];
    ContextTask {
        id: t.id(),
        path: at.path.clone(),
        line: t.location.line,
        title: t.title.clone(),
    }
}

#[allow(clippy::too_many_arguments)] // one item's fields, named at each call
fn entry(
    kind: ContextKind,
    path: VaultPath,
    line: Option<u32>,
    id: Option<String>,
    heading: Option<String>,
    title: String,
    reason: ContextReason,
    tier: ContextTier,
    text: String,
) -> ContextEntry {
    let mut e = ContextEntry {
        kind,
        path,
        line,
        id,
        heading,
        title,
        reason,
        tier,
        text,
        name: String::new(),
    };
    // The most specific of its names: a section's `path#heading`, not its note's path.
    e.name = e.names().pop().unwrap_or_default();
    e
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn rules_are_agents_md_outside_the_managed_block() {
        let text = format!(
            "Be brief.\n{GUIDE_START_MARKER}\n<!-- allmend:guide-version 15 -->\nguide\n{GUIDE_END_MARKER}\nUse British English.\n"
        );
        assert_eq!(user_rules(&text), "Be brief.\nUse British English.");
        assert_eq!(user_rules("Only mine\n"), "Only mine");
        assert_eq!(
            user_rules(&format!("{GUIDE_START_MARKER}\nx\n{GUIDE_END_MARKER}\n")),
            ""
        );
    }

    #[test]
    fn title_words_are_long_words_once() {
        assert_eq!(
            title_words("Draft the venue shortlist for the Venue #events 2027"),
            // R-3.10.34: "words of at least four letters or digits", so the year is searched
            // too (it was dropped before, against the spec; review vault-core-session#4).
            ["Draft", "venue", "shortlist", "events", "2027"]
        );
        assert_eq!(title_words("Budget 2027 #q1"), ["Budget", "2027"]);
        assert_eq!(title_words("a to be"), [] as [std::string::String; 0]);
    }

    #[test]
    fn a_link_bullets_why_is_the_text_after_its_link() {
        for (bullet, want) in [
            ("[[Venue]] — the shortlist", "the shortlist"),
            ("[[Venue]]: why", "why"),
            ("[[Venue]] - kept", "kept"),
            ("[[Venue]]", ""),
            ("[Venue](Venue.md) – en dash", "en dash"),
        ] {
            let note = ParsedNote::parse(
                VaultPath::new("Inbox.md").unwrap(),
                format!("- [ ] Q\n  Context:\n    - {bullet}\n"),
            );
            let list = note.context(0).unwrap();
            assert_eq!(bullet_why(&note, &list.items[0]), want, "{bullet}");
        }
    }

    #[test]
    fn tiers_have_names() {
        for t in [
            ContextTier::Attached,
            ContextTier::Rules,
            ContextTier::Neighbours,
        ] {
            assert_eq!(ContextTier::from_name(t.name()), Some(t));
        }
        assert_eq!(ContextTier::from_name("expanded"), None);
        assert_eq!(ContextTier::Attached.name(), "attached");
        assert_eq!(ContextTier::Rules.name(), "rules");
        assert!(!ContextTier::Task.found() && !ContextTier::Attached.found());
        assert!(ContextTier::Related.found());
    }
}
