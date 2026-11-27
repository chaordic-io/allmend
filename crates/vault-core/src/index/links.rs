//! Link resolution (01 "Links") and backlinks (R-3.2.22, R-3.2.23).

use serde::{Deserialize, Serialize};

use super::Index;
use super::derived::fold;
use super::record::LinkRecord;
use crate::ids::TaskId;
use crate::model::{LinkKind, LinkSyntax, Span};
use crate::ops::resolve::{self, LinkTables, Table};
use crate::paths::VaultPath;

/// What a link points at, once resolved.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkTarget {
    /// A note.
    Note(VaultPath),
    /// A task: its note and its position in the note's task list.
    Task(VaultPath, usize),
    /// A file that is not a note (an attachment, R-3.1.59). The index itself knows only notes:
    /// the session resolves a link to a file when no note matches it.
    File(VaultPath),
}

/// A link as the UI has it from the core's parse ([`crate::model::Link`]), to resolve
/// (R-3.6.19): what it points at, how it was written and its target.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LinkRef {
    /// What kind of link it is.
    pub kind: LinkKind,
    /// How it was written: a markdown link's target is a path relative to its note.
    pub syntax: LinkSyntax,
    /// The target as the parse gives it (without the heading part).
    pub target: String,
}

/// What to find backlinks to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BacklinkTarget {
    /// A note, by path.
    Note(VaultPath),
    /// A task, by id (`[[@t-8f2k]]` links).
    Task(TaskId),
}

/// A link pointing at the target.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Backlink {
    /// The note the link is in.
    pub source: VaultPath,
    /// The task the link is written in (its line or description), if any.
    pub task: Option<usize>,
    /// The link's position in the source note's links.
    pub link: usize,
    /// The link's bytes in the source note.
    pub span: Span,
}

/// A link written in a note, with what it resolves to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingLink {
    /// What kind of link it is.
    pub kind: LinkKind,
    /// The target as written.
    pub target: String,
    /// The heading part, if any.
    pub heading: Option<String>,
    /// The task the link is written in, if any.
    pub task: Option<usize>,
    /// The link's bytes in the note.
    pub span: Span,
    /// What it points at, or `None` when nothing in the vault matches (or it is external).
    pub resolved: Option<LinkTarget>,
}

impl LinkTables for Index {
    fn first(
        &self,
        table: Table,
        key: &str,
        prefer: &dyn Fn(&VaultPath) -> bool,
    ) -> Option<VaultPath> {
        let map = match table {
            Table::Path => &self.derived.by_path,
            Table::Name => &self.derived.by_name,
            Table::Title => &self.derived.by_title,
        };
        let set = map.get(key)?;
        set.iter()
            .find(|p| prefer(p))
            .or_else(|| set.first())
            .cloned()
    }
}

impl Index {
    /// The links written in a note, resolved, in order.
    #[must_use]
    pub fn links_from(&self, path: &VaultPath) -> Vec<OutgoingLink> {
        let Some(entry) = self.files.get(path) else {
            return Vec::new();
        };
        entry
            .links
            .iter()
            .map(|l| OutgoingLink {
                kind: l.kind,
                target: l.target.clone(),
                heading: l.heading.clone(),
                task: l.task,
                span: l.span,
                resolved: self.resolve(path, l),
            })
            .collect()
    }

    /// Resolves a link written in `from` (R-3.2.22).
    pub(crate) fn resolve(&self, from: &VaultPath, link: &LinkRecord) -> Option<LinkTarget> {
        self.resolve_parts(from, link.kind, link.markdown, &link.target)
    }

    /// What a link written in `from` points at (R-3.2.22), by the same rules as
    /// [`Index::links_from`] and the backlinks: `None` when nothing in the vault matches or the
    /// link is external.
    #[must_use]
    pub fn resolve_link(&self, from: &VaultPath, link: &LinkRef) -> Option<LinkTarget> {
        self.resolve_parts(
            from,
            link.kind,
            link.syntax == LinkSyntax::Markdown,
            &link.target,
        )
    }

    fn resolve_parts(
        &self,
        from: &VaultPath,
        kind: LinkKind,
        markdown: bool,
        target: &str,
    ) -> Option<LinkTarget> {
        match kind {
            LinkKind::External => None,
            LinkKind::Task => {
                let id = TaskId::parse(target).ok()?;
                let (p, i) = self.derived.task_ids.get(&id)?.first()?;
                Some(LinkTarget::Task(p.clone(), *i))
            }
            _ if target.is_empty() => Some(LinkTarget::Note(from.clone())),
            _ if markdown => resolve::resolve_markdown(self, from, target).map(LinkTarget::Note),
            _ => self.resolve_name(target).map(LinkTarget::Note),
        }
    }

    /// A note named by a wiki target, by the one resolver ([`resolve::resolve_wiki`],
    /// R-3.2.22).
    pub(crate) fn resolve_name(&self, target: &str) -> Option<VaultPath> {
        resolve::resolve_wiki(self, target)
    }

    /// Every link pointing at `target`, in source path and link order (R-3.2.23).
    #[must_use]
    pub fn backlinks(&self, target: &BacklinkTarget) -> Vec<Backlink> {
        let keys: Vec<String> = match target {
            BacklinkTarget::Task(id) => vec![format!("t:{id}")],
            BacklinkTarget::Note(p) => {
                let Some(e) = self.files.get(p) else {
                    return Vec::new();
                };
                // Folded first, so a note `Plan.MD` loses its extension as `plan.md` does.
                let path = fold(p.as_str());
                let bare = path.strip_suffix(".md").unwrap_or(&path);
                vec![
                    format!("p:{path}"),
                    format!("p:{bare}"),
                    format!("w:{path}"),
                    format!("w:{bare}"),
                    format!("w:{}", fold(p.file_name())),
                    format!("w:{}", fold(p.file_stem())),
                    format!("w:{}", fold(&e.title)),
                ]
            }
        };
        let mut found = std::collections::BTreeSet::<(VaultPath, usize)>::new();
        for key in keys {
            if let Some(set) = self.derived.link_keys.get(&key) {
                found.extend(set.iter().cloned());
            }
        }
        found
            .into_iter()
            .filter_map(|(source, i)| {
                let link = self.files.get(&source)?.links.get(i)?;
                let points_here = match target {
                    BacklinkTarget::Task(id) => {
                        link.kind == LinkKind::Task && link.target == id.as_str()
                    }
                    BacklinkTarget::Note(p) => {
                        self.resolve(&source, link) == Some(LinkTarget::Note(p.clone()))
                    }
                };
                points_here.then_some(Backlink {
                    task: link.task,
                    link: i,
                    span: link.span,
                    source,
                })
            })
            .collect()
    }
}
