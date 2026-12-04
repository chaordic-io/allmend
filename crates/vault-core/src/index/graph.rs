// SPDX-License-Identifier: AGPL-3.0-or-later
//! The link graph (R-3.2.36, R-3.2.37; docs/proposals/insights.md §3.1, §3.2): every note's links
//! resolved once and kept up to date as files change, with the counters note health reads
//! (links in and out per note, broken links, orphans, hubs), and the bounded answers the graph
//! views draw: a note's neighbourhood and a filtered overview that clusters by folder.
//!
//! Templates (R-3.1.75) are no part of it (R-3.2.36; assumed 2026-12-04, not confirmed): a
//! template is no node, its links are no edges, and a link to one is neither an edge nor broken.
//! Whether a note is a template follows from its path and the `templates` setting alone, so a
//! note moved in or out of the templates folder is one removal and one addition here, and a
//! changed setting rebuilds the graph.
//!
//! A link's resolution depends on other notes (a new note `Plan` makes `[[Plan]]` resolve), so a
//! change to one file re-resolves only the links filed under the keys that file is found by
//! (its path, names and title, and its tasks' ids, the keys of [`super::derived::link_key`]):
//! no other link can change its target. Inside [`Index::bulk`] the graph is rebuilt once at the
//! end instead. Either way it equals a fresh build's (R-3.2.19), which a property test pins.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::Index;
use super::derived::fold;
use super::links::LinkTarget;
use super::record::{FileEntry, LinkRecord};
use crate::ids::TaskId;
use crate::model::{LinkKind, TaskStatus};
use crate::paths::VaultPath;

/// The most nodes a neighbourhood or an overview returns when the caller names no bound, and
/// the note count above which an overview clusters (decision
/// 2026-11-28-insights-are-built-for-100-000-note-vaults-local-graph-first: 2,000).
pub const GRAPH_MAX_NODES: usize = 2_000;

/// The deepest neighbourhood (R-3.2.37).
pub const GRAPH_MAX_DEPTH: u8 = 3;

/// What one link counts as in the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Resolved {
    /// Not counted: an external link, a link in the bookmarks note (R-3.3.99), or a link to a
    /// template (R-3.2.36).
    Skip,
    /// Names nothing in the vault's notes (the session also checks attachments, R-3.1.59).
    Broken,
    /// A note or a task.
    To(LinkTarget),
}

impl Resolved {
    /// The note the link points at, when it points at one other than `from` (a self link is
    /// no edge).
    fn other_note<'a>(&'a self, from: &VaultPath) -> Option<&'a VaultPath> {
        match self {
            Self::To(LinkTarget::Note(p) | LinkTarget::Task(p, _)) if p != from => Some(p),
            _ => None,
        }
    }
}

/// The note a link target belongs to.
fn note_of(target: &LinkTarget) -> &VaultPath {
    match target {
        LinkTarget::Note(p) | LinkTarget::Task(p, _) | LinkTarget::File(p) => p,
    }
}

/// The resolved graph and its counters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LinkGraph {
    /// Each note's links, resolved, in written order. Every indexed note but the templates has
    /// an entry (R-3.2.36), so its keys are the graph's notes.
    out: BTreeMap<VaultPath, Vec<Resolved>>,
    /// Per note, the links from other notes pointing at it or one of its tasks (only non-zero).
    inbound: BTreeMap<VaultPath, u32>,
    /// Per note, its links pointing at another note or its tasks (only non-zero).
    outbound: BTreeMap<VaultPath, u32>,
    /// Links naming nothing: (source note, link position).
    broken: BTreeSet<(VaultPath, usize)>,
    /// Notes with links in, most first, then in path order.
    hubs: BTreeSet<(Reverse<u32>, VaultPath)>,
    /// Notes with no link in or out (the bookmarks note is never one).
    orphans: BTreeSet<VaultPath>,
    /// Links between two different notes.
    edges: usize,
}

fn bump(map: &mut BTreeMap<VaultPath, u32>, key: &VaultPath, up: bool) -> (u32, u32) {
    let old = map.get(key).copied().unwrap_or(0);
    let new = if up {
        old.saturating_add(1)
    } else {
        old.saturating_sub(1)
    };
    if new == 0 {
        map.remove(key);
    } else {
        map.insert(key.clone(), new);
    }
    (old, new)
}

impl LinkGraph {
    /// Counts (`add`) or uncounts one link of `from`.
    fn apply(&mut self, from: &VaultPath, i: usize, r: &Resolved, add: bool) {
        match r {
            Resolved::Skip => {}
            Resolved::Broken => {
                if add {
                    self.broken.insert((from.clone(), i));
                } else {
                    self.broken.remove(&(from.clone(), i));
                }
            }
            Resolved::To(_) => {
                let Some(to) = r.other_note(from) else {
                    return;
                };
                bump(&mut self.outbound, from, add);
                let (old, new) = bump(&mut self.inbound, to, add);
                self.hubs.remove(&(Reverse(old), to.clone()));
                if new > 0 {
                    self.hubs.insert((Reverse(new), to.clone()));
                }
                if add {
                    self.edges += 1;
                } else {
                    self.edges = self.edges.saturating_sub(1);
                }
            }
        }
    }

    /// Puts `p` in or out of the orphans by its counts now.
    fn fix_orphan(&mut self, p: &VaultPath, bookmarks: Option<&str>) {
        let orphan = self.out.contains_key(p)
            && !self.inbound.contains_key(p)
            && !self.outbound.contains_key(p)
            && bookmarks.is_none_or(|b| p.case_key() != b);
        if orphan {
            self.orphans.insert(p.clone());
        } else {
            self.orphans.remove(p);
        }
    }
}

/// The keys a note is found by in the link tables (path, path without `.md`, name, stem, title),
/// as [`super::derived::link_key`] files links under them: a link whose target can name the note
/// is filed under one of these, and no other link can.
pub(crate) fn note_keys(path: &VaultPath, title: &str) -> Vec<String> {
    // Folded first, so a note `Plan.MD` loses its extension as `plan.md` does.
    let folded = fold(path.as_str());
    let bare = folded.strip_suffix(".md").unwrap_or(&folded).to_owned();
    vec![
        format!("p:{folded}"),
        format!("p:{bare}"),
        format!("w:{folded}"),
        format!("w:{bare}"),
        format!("w:{}", fold(path.file_name())),
        format!("w:{}", fold(path.file_stem())),
        format!("w:{}", fold(title)),
    ]
}

/// The ids of a note's tasks of the vault, with their positions (none for a template's or a
/// procedure's, R-3.1.75, R-3.1.77).
fn task_ids(e: &FileEntry, hidden: bool) -> Vec<(&TaskId, usize)> {
    if hidden {
        return Vec::new();
    }
    e.tasks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| t.id.as_ref().map(|id| (id, i)))
        .collect()
}

/// Counts over the whole graph (R-3.2.36).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphCounts {
    /// Notes in the graph: every note but the templates (R-3.2.36).
    pub notes: usize,
    /// Links between two different notes (a link to a task counts for its note).
    pub links: usize,
    /// Links naming no note or task (links to attachments included; the session leaves those
    /// out, R-3.1.59).
    pub broken: usize,
    /// Notes of the graph (no templates) with no link in or out.
    pub orphans: usize,
}

/// What a graph node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphNodeKind {
    /// A note.
    Note,
    /// A task of the centre note.
    Task,
    /// A folder standing for the notes under it, in an overview (R-3.2.37).
    Cluster,
}

/// One node of a graph answer (R-3.2.37).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNode {
    /// Note, task or cluster.
    pub kind: GraphNodeKind,
    /// The note (for a task, its note; for a cluster, its folder).
    pub path: VaultPath,
    /// For a task, its position in the note's tasks.
    pub task: Option<usize>,
    /// The note's or task's title; a cluster's folder name.
    pub title: String,
    /// A task's status.
    pub status: Option<TaskStatus>,
    /// Hops from the centre (0: the centre and its tasks); 0 in an overview.
    pub depth: u8,
    /// Links from other notes into the note (for a cluster, into its notes from outside it).
    pub backlinks: u32,
    /// For a cluster, how many notes it stands for; 1 for a note, 0 for a task.
    pub notes: u32,
}

/// What a graph edge stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphEdgeKind {
    /// Links written in `from` pointing at `to`.
    Link,
    /// The note `from` holds the task `to`.
    Task,
    /// The task `from` is `@blocked-by` `to` (R-3.1.70).
    BlockedBy,
}

/// One edge, between two nodes of the same answer, by position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphEdge {
    /// The source node's position in `nodes`.
    pub from: usize,
    /// The target node's position in `nodes`.
    pub to: usize,
    /// What it stands for.
    pub kind: GraphEdgeKind,
    /// How many links it stands for (1 for a task or blocker edge).
    pub count: u32,
}

/// A bounded part of the graph (R-3.2.37).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subgraph {
    /// The nodes: the centre first, then by depth, most linked first, then path order.
    pub nodes: Vec<GraphNode>,
    /// Edges between them, in node order.
    pub edges: Vec<GraphEdge>,
    /// Whether nodes were left out to stay within the bound.
    pub truncated: bool,
    /// Whether the notes were folded into folder clusters (overview only).
    pub clustered: bool,
    /// The notes the request matched (the centre's reach within the depth, or the overview's
    /// filtered set), before any bound.
    pub matched: usize,
}

/// Which notes an overview covers (R-3.2.37).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphFilter {
    /// Only notes under this folder, letter case ignored.
    #[serde(default)]
    pub folder: Option<String>,
    /// Only notes carrying this tag or one nested under it (R-3.2.12).
    #[serde(default)]
    pub tag: Option<String>,
}

impl Index {
    fn bookmarks_key(&self) -> Option<String> {
        self.config.bookmarks.as_ref().map(VaultPath::case_key)
    }

    /// What link `i` of `from` counts as. A link to a template counts for nothing: the
    /// template is no node, and the link names something, so it is not broken (R-3.2.36).
    fn resolution(&self, from: &VaultPath, link: &LinkRecord, skip_all: bool) -> Resolved {
        if skip_all || link.kind == LinkKind::External {
            return Resolved::Skip;
        }
        match self.resolve(from, link) {
            None => Resolved::Broken,
            Some(t @ (LinkTarget::Note(_) | LinkTarget::Task(..)))
                if self.is_template(note_of(&t)) =>
            {
                Resolved::Skip
            }
            Some(t) => Resolved::To(t),
        }
    }

    fn resolutions(&self, e: &FileEntry, bookmarks: Option<&str>) -> Vec<Resolved> {
        let skip = bookmarks.is_some_and(|b| e.path.case_key() == b);
        e.links
            .iter()
            .map(|l| self.resolution(&e.path, l, skip))
            .collect()
    }

    /// Resolves every link again (a bulk build's end, a changed templates folder or bookmarks
    /// note).
    pub(crate) fn rebuild_graph(&mut self) {
        let bookmarks = self.bookmarks_key();
        let mut g = LinkGraph::default();
        // A wiki or task link's target names the same note or task from any note (only a
        // markdown link's and an empty target's depend on where they are written), so each is
        // resolved once.
        let mut known: HashMap<(bool, &str), Resolved> = HashMap::new();
        for e in self.files.values().filter(|e| !self.is_template(&e.path)) {
            let skip = bookmarks.as_deref().is_some_and(|b| e.path.case_key() == b);
            let res: Vec<Resolved> = e
                .links
                .iter()
                .map(|l| {
                    let shared = !skip
                        && !l.markdown
                        && l.kind != LinkKind::External
                        && !l.target.trim().is_empty();
                    if !shared {
                        return self.resolution(&e.path, l, skip);
                    }
                    known
                        .entry((l.kind == LinkKind::Task, l.target.as_str()))
                        .or_insert_with(|| self.resolution(&e.path, l, false))
                        .clone()
                })
                .collect();
            for (i, r) in res.iter().enumerate() {
                g.apply(&e.path, i, r, true);
            }
            g.out.insert(e.path.clone(), res);
        }
        for p in self.files.keys() {
            g.fix_orphan(p, bookmarks.as_deref());
        }
        self.graph = g;
    }

    /// Brings the graph up to date after the file at `path` changed from `old` (`None`: it was
    /// new) to what the index now holds (absent: removed). The derived tables are already
    /// up to date.
    pub(crate) fn graph_changed(&mut self, path: &VaultPath, old: Option<&FileEntry>) {
        if self.projects_pending.is_some() {
            self.graph_stale = true;
            return;
        }
        let bookmarks = self.bookmarks_key();
        let mut g = std::mem::take(&mut self.graph);
        let mut touched: BTreeSet<VaultPath> = BTreeSet::new();
        touched.insert(path.clone());
        if let Some(res) = g.out.remove(path) {
            for (i, r) in res.iter().enumerate() {
                if let Some(to) = r.other_note(path) {
                    touched.insert(to.clone());
                }
                g.apply(path, i, r, false);
            }
        }
        let new = self.files.get(path);
        // A template has no entry: its links count for nothing (R-3.2.36).
        if let Some(e) = new.filter(|e| !self.is_template(&e.path)) {
            let res = self.resolutions(e, bookmarks.as_deref());
            for (i, r) in res.iter().enumerate() {
                if let Some(to) = r.other_note(path) {
                    touched.insert(to.clone());
                }
                g.apply(path, i, r, true);
            }
            g.out.insert(path.clone(), res);
        }
        // The keys whose tables changed: the note's names when it came, went or got another
        // title; its tasks' ids when they or their positions changed.
        let mut keys: BTreeSet<String> = BTreeSet::new();
        if old.map(|o| &o.title) != new.map(|n| &n.title) {
            for e in [old, new].into_iter().flatten() {
                keys.extend(note_keys(&e.path, &e.title));
            }
        }
        let old_ids = old.map_or_else(Vec::new, |o| task_ids(o, self.hides_tasks(o)));
        let new_ids = new.map_or_else(Vec::new, |n| task_ids(n, self.hides_tasks(n)));
        if old_ids != new_ids {
            keys.extend(
                old_ids
                    .iter()
                    .chain(&new_ids)
                    .map(|(id, _)| format!("t:{id}")),
            );
        }
        let sources: BTreeSet<&(VaultPath, usize)> = keys
            .iter()
            .filter_map(|k| self.derived.link_keys.get(k))
            .flatten()
            .filter(|(s, _)| s != path)
            .collect();
        for (src, i) in sources {
            let (Some(e), Some(res)) = (self.files.get(src), g.out.get(src)) else {
                continue;
            };
            let (Some(link), Some(before)) = (e.links.get(*i), res.get(*i)) else {
                continue;
            };
            let skip = bookmarks.as_deref().is_some_and(|b| src.case_key() == b);
            let after = self.resolution(src, link, skip);
            if &after == before {
                continue;
            }
            let before = before.clone();
            for r in [&before, &after] {
                if let Some(to) = r.other_note(src) {
                    touched.insert(to.clone());
                }
            }
            touched.insert(src.clone());
            g.apply(src, *i, &before, false);
            g.apply(src, *i, &after, true);
            if let Some(slot) = g.out.get_mut(src).and_then(|v| v.get_mut(*i)) {
                *slot = after;
            }
        }
        for p in &touched {
            g.fix_orphan(p, bookmarks.as_deref());
        }
        self.graph = g;
    }

    /// The graph's counts (R-3.2.36).
    #[must_use]
    pub fn graph_counts(&self) -> GraphCounts {
        GraphCounts {
            notes: self.graph.out.len(),
            links: self.graph.edges,
            broken: self.graph.broken.len(),
            orphans: self.graph.orphans.len(),
        }
    }

    /// The notes of the graph, in path order: every indexed note but the templates
    /// (R-3.2.36).
    pub fn graph_notes(&self) -> impl Iterator<Item = &VaultPath> {
        self.graph.out.keys()
    }

    /// Links from other notes into `path` (or its tasks), and its links to other notes.
    #[must_use]
    pub fn link_degree(&self, path: &VaultPath) -> (u32, u32) {
        (
            self.graph.inbound.get(path).copied().unwrap_or(0),
            self.graph.outbound.get(path).copied().unwrap_or(0),
        )
    }

    /// Notes with no link in or out, in path order, after `after` (R-3.2.36).
    pub fn orphans_after<'a>(
        &'a self,
        after: Option<&VaultPath>,
    ) -> impl Iterator<Item = &'a VaultPath> + 'a {
        use std::ops::Bound;
        let start = after.map_or(Bound::Unbounded, |a| Bound::Excluded(a.clone()));
        self.graph.orphans.range((start, Bound::Unbounded))
    }

    /// Notes with links in, most first, then in path order, after the entry `after` (R-3.2.36).
    pub fn hubs_after<'a>(
        &'a self,
        after: Option<(u32, &VaultPath)>,
    ) -> impl Iterator<Item = (&'a VaultPath, u32)> + 'a {
        use std::ops::Bound;
        let start = after.map_or(Bound::Unbounded, |(n, p)| {
            Bound::Excluded((Reverse(n), p.clone()))
        });
        self.graph
            .hubs
            .range((start, Bound::Unbounded))
            .map(|(Reverse(n), p)| (p, *n))
    }

    /// Links naming no note or task, by source note and link position, after `after`
    /// (R-3.2.36), each borrowed from the index: cheap to filter and count, since its line is
    /// worked out only by [`Index::broken_link`] for the entries a caller keeps.
    pub fn broken_refs_after<'a>(
        &'a self,
        after: Option<&(VaultPath, usize)>,
    ) -> impl Iterator<Item = BrokenRef<'a>> + 'a {
        use std::ops::Bound;
        let start = after.map_or(Bound::Unbounded, |a| Bound::Excluded(a.clone()));
        self.graph
            .broken
            .range((start, Bound::Unbounded))
            .filter_map(|(p, i)| {
                let l = self.files.get(p)?.links.get(*i)?;
                Some(BrokenRef {
                    source: p,
                    link: *i,
                    kind: l.kind,
                    markdown: l.markdown,
                    target: &l.target,
                })
            })
    }

    /// A broken link with its target as written and its line (R-3.2.36).
    #[must_use]
    pub fn broken_link(&self, r: &BrokenRef<'_>) -> BrokenLink {
        let line = self.files.get(r.source).and_then(|e| {
            let l = e.links.get(r.link)?;
            Some(
                e.source[..l.span.start.min(e.source.len())]
                    .matches('\n')
                    .count()
                    + 1,
            )
        });
        BrokenLink {
            source: r.source.clone(),
            link: r.link,
            kind: r.kind,
            markdown: r.markdown,
            target: r.target.to_owned(),
            line: line.map_or(1, |n| u32::try_from(n).unwrap_or(u32::MAX)),
        }
    }

    /// [`Index::broken_refs_after`], each with its line.
    pub fn broken_after<'a>(
        &'a self,
        after: Option<&(VaultPath, usize)>,
    ) -> impl Iterator<Item = BrokenLink> + 'a {
        self.broken_refs_after(after)
            .map(move |r| self.broken_link(&r))
    }

    /// The notes linked from `path` or linking to it (a link to one of its tasks included),
    /// each once, without `path` itself.
    fn neighbours(&self, path: &VaultPath) -> BTreeSet<&VaultPath> {
        let mut out: BTreeSet<&VaultPath> = BTreeSet::new();
        if let Some(res) = self.graph.out.get(path) {
            out.extend(res.iter().filter_map(|r| r.other_note(path)));
        }
        for (src, _) in self.incoming(path) {
            out.insert(src);
        }
        out
    }

    /// The notes one link from a note of `ring`, in or out, that are not yet in `reached`
    /// (they join it), in no particular order. With `scan`, found in one pass over every link
    /// (cheaper for a ring that is a good part of the vault) instead of a lookup per note; both
    /// give the same notes.
    pub(crate) fn next_ring<'a>(
        &'a self,
        ring: &[&'a VaultPath],
        reached: &mut HashSet<&'a VaultPath>,
        scan: bool,
    ) -> Vec<&'a VaultPath> {
        let mut next = Vec::new();
        if scan {
            let ring: HashSet<&VaultPath> = ring.iter().copied().collect();
            for (src, res) in &self.graph.out {
                let from_ring = ring.contains(src);
                for to in res.iter().filter_map(|r| r.other_note(src)) {
                    if from_ring && reached.insert(to) {
                        next.push(to);
                    }
                    if ring.contains(to) && reached.insert(src) {
                        next.push(src);
                    }
                }
            }
        } else {
            for p in ring {
                for n in self.neighbours(p) {
                    if reached.insert(n) {
                        next.push(n);
                    }
                }
            }
        }
        next
    }

    /// Whether [`Index::next_ring`] should scan every link for `ring`: when the ring is more
    /// than a sixteenth of the vault, a backlink lookup per note costs more than one pass.
    fn scan_for(&self, ring: &[&VaultPath]) -> bool {
        ring.len().saturating_mul(16) > self.graph.out.len()
    }

    /// The links from other notes pointing at `path` or one of its tasks, with their
    /// resolution, through the link keys (as backlinks are found, R-3.2.23).
    fn incoming<'a>(&'a self, path: &VaultPath) -> Vec<(&'a VaultPath, usize)> {
        let Some(e) = self.files.get(path) else {
            return Vec::new();
        };
        let mut keys = note_keys(path, &e.title);
        keys.extend(
            task_ids(e, self.hides_tasks(e))
                .into_iter()
                .map(|(id, _)| format!("t:{id}")),
        );
        let mut found: BTreeSet<&(VaultPath, usize)> = BTreeSet::new();
        for k in &keys {
            if let Some(set) = self.derived.link_keys.get(k) {
                found.extend(set.iter());
            }
        }
        found
            .into_iter()
            .filter(|(src, i)| {
                src != path
                    && self
                        .graph
                        .out
                        .get(src)
                        .and_then(|r| r.get(*i))
                        .and_then(|r| r.other_note(src))
                        == Some(path)
            })
            .map(|(src, i)| (src, *i))
            .collect()
    }

    /// The neighbourhood of `centre` (R-3.2.37): the notes within `depth` links of it (1 to
    /// [`GRAPH_MAX_DEPTH`]), in or out, at most `max_nodes` nodes in all; at each depth the
    /// most linked notes come first. With `tasks`, the centre's tasks are nodes too, with the
    /// links written in them and to them, and their blockers. A template centre is the one node,
    /// with no edges (R-3.2.36: its links count for nothing). `None` when `centre` is no note.
    #[must_use]
    pub fn neighbourhood(
        &self,
        centre: &VaultPath,
        depth: u8,
        max_nodes: usize,
        tasks: bool,
    ) -> Option<Subgraph> {
        let entry = self.files.get(centre)?;
        let depth = depth.clamp(1, GRAPH_MAX_DEPTH);
        let max_nodes = max_nodes.max(1);
        let mut sub = Subgraph::default();
        let mut at: BTreeMap<&VaultPath, usize> = BTreeMap::new();
        let push_note = |sub: &mut Subgraph, p: &VaultPath, d: u8| {
            sub.nodes.push(self.note_node(p, d));
            sub.nodes.len() - 1
        };
        at.insert(centre, push_note(&mut sub, centre, 0));
        let mut reached: HashSet<&VaultPath> = HashSet::from([centre]);
        let mut frontier: Vec<&VaultPath> = vec![centre];
        for d in 1..=depth {
            let scan = self.scan_for(&frontier);
            let mut ranked = self.next_ring(&frontier, &mut reached, scan);
            if sub.nodes.len() < max_nodes {
                ranked.sort_by_key(|p| (Reverse(self.link_degree(p).0), *p));
            }
            for p in &ranked {
                if sub.nodes.len() >= max_nodes {
                    sub.truncated = true;
                    break;
                }
                at.insert(p, push_note(&mut sub, p, d));
            }
            // The reach goes on through every note reached, shown or not, so `matched` counts
            // the whole reach within the depth.
            frontier = ranked;
        }
        sub.matched = reached.len();
        // The centre's tasks, as far as the bound allows.
        let mut task_at: BTreeMap<usize, usize> = BTreeMap::new();
        if tasks && !self.hides_tasks(entry) {
            for (i, t) in entry.tasks.iter().enumerate() {
                if sub.nodes.len() >= max_nodes {
                    sub.truncated = true;
                    break;
                }
                sub.nodes.push(GraphNode {
                    kind: GraphNodeKind::Task,
                    path: centre.clone(),
                    task: Some(i),
                    title: t.title.clone(),
                    status: Some(t.status),
                    depth: 0,
                    backlinks: 0,
                    notes: 0,
                });
                task_at.insert(i, sub.nodes.len() - 1);
            }
        }
        sub.edges = self.neighbourhood_edges(centre, entry, &at, &task_at);
        Some(sub)
    }

    /// A neighbourhood's edges: the links between its nodes (from the centre's task a link is
    /// written in, to the centre's task it names), the centre's tasks, and their blockers where
    /// the blocker's note (or task) is a node.
    fn neighbourhood_edges(
        &self,
        centre: &VaultPath,
        entry: &FileEntry,
        at: &BTreeMap<&VaultPath, usize>,
        task_at: &BTreeMap<usize, usize>,
    ) -> Vec<GraphEdge> {
        let mut edges: BTreeMap<(usize, usize, GraphEdgeKind), u32> = BTreeMap::new();
        for &t in task_at.values() {
            edges.insert((0, t, GraphEdgeKind::Task), 1);
        }
        for (&src, &from_note) in at {
            let (Some(e), Some(res)) = (self.files.get(src), self.graph.out.get(src)) else {
                continue;
            };
            for (link, r) in e.links.iter().zip(res) {
                let Resolved::To(target) = r else { continue };
                let Some(&to_note) = at.get(note_of(target)) else {
                    continue;
                };
                let from = match link.task {
                    Some(t) if src == centre => task_at.get(&t).copied().unwrap_or(from_note),
                    _ => from_note,
                };
                let to = match target {
                    LinkTarget::Task(p, t) if p == centre => {
                        task_at.get(t).copied().unwrap_or(to_note)
                    }
                    _ => to_note,
                };
                if from != to {
                    *edges.entry((from, to, GraphEdgeKind::Link)).or_insert(0) += 1;
                }
            }
        }
        // The centre's tasks' blockers, where the blocker's note (or task) is in the answer.
        for (&i, &from) in task_at {
            let Some(t) = entry.tasks.get(i) else {
                continue;
            };
            for b in t.blocked_by.iter().filter_map(|v| TaskId::parse(v).ok()) {
                let Some((p, bi)) = self.derived.task_ids.get(&b).and_then(|s| s.first()) else {
                    continue;
                };
                let to = if p == centre {
                    task_at.get(bi).copied()
                } else {
                    at.get(p).copied()
                };
                if let Some(to) = to.filter(|&to| to != from) {
                    edges.insert((from, to, GraphEdgeKind::BlockedBy), 1);
                }
            }
        }
        edges
            .into_iter()
            .map(|((from, to, kind), count)| GraphEdge {
                from,
                to,
                kind,
                count,
            })
            .collect()
    }

    /// A note as a node.
    fn note_node(&self, p: &VaultPath, depth: u8) -> GraphNode {
        GraphNode {
            kind: GraphNodeKind::Note,
            path: p.clone(),
            task: None,
            title: self
                .files
                .get(p)
                .map_or_else(String::new, |e| e.title.clone()),
            status: None,
            depth,
            backlinks: self.link_degree(p).0,
            notes: 1,
        }
    }

    /// The notes an overview covers, in path order: the graph's notes (no template, R-3.2.36)
    /// the filter takes.
    fn filtered(&self, filter: &GraphFilter) -> Vec<&VaultPath> {
        let folder = filter
            .folder
            .as_deref()
            .map(|f| f.trim_matches('/'))
            .filter(|f| !f.is_empty());
        let tag = filter.tag.as_deref().map(fold);
        self.files
            .values()
            .filter(|e| self.graph.out.contains_key(&e.path))
            .filter(|e| folder.is_none_or(|f| super::is_template_in(f, &e.path)))
            .filter(|e| {
                tag.as_deref().is_none_or(|q| {
                    e.tags
                        .iter()
                        .any(|t| crate::model::fold::nested_within(&fold(t), q))
                })
            })
            .map(|e| &e.path)
            .collect()
    }

    /// An overview of the notes `filter` covers (R-3.2.37): every note with the links between
    /// them when there are at most `max_nodes`; else one cluster per folder directly under the
    /// filter's folder (letter case ignored), sized by its notes, plus the most linked notes
    /// directly in it as far as the bound allows. Clusters count against the bound too: with
    /// more folders than `max_nodes`, only the most linked (by their links in from outside
    /// them) are kept, in folder order. Whenever a cluster or note is left out, `truncated` is
    /// set. Edges count the links between two nodes.
    #[must_use]
    pub fn graph_overview(&self, filter: &GraphFilter, max_nodes: usize) -> Subgraph {
        let max_nodes = max_nodes.max(1);
        let notes = self.filtered(filter);
        let mut sub = Subgraph {
            matched: notes.len(),
            ..Subgraph::default()
        };
        // The node of each covered note: its own, or its cluster's.
        let mut node_of: HashMap<&VaultPath, usize> = HashMap::new();
        let note_node = |p: &VaultPath| self.note_node(p, 0);
        if notes.len() <= max_nodes {
            for p in &notes {
                sub.nodes.push(note_node(p));
                node_of.insert(p, sub.nodes.len() - 1);
            }
        } else {
            sub.clustered = true;
            let base = filter
                .folder
                .as_deref()
                .map(|f| f.trim_matches('/'))
                .filter(|f| !f.is_empty());
            // The folder segment under `base` (as the first note spells it), or none for a
            // note directly in it.
            let depth = base.map_or(0, |b| b.split('/').count());
            let mut clusters: BTreeMap<String, (String, Vec<&VaultPath>)> = BTreeMap::new();
            let mut direct: Vec<&VaultPath> = Vec::new();
            for p in &notes {
                let parts: Vec<&str> = p.as_str().split('/').collect();
                if parts.len() > depth + 1 {
                    let folder = parts[..=depth].join("/");
                    clusters
                        .entry(fold(&folder))
                        .or_insert_with(|| (folder, Vec::new()))
                        .1
                        .push(p);
                } else {
                    direct.push(p);
                }
            }
            let mut clusters: Vec<(String, Vec<&VaultPath>)> = clusters.into_values().collect();
            sub.truncated |= self.keep_most_linked(&mut clusters, max_nodes);
            for (folder, members) in clusters {
                let idx = sub.nodes.len();
                let title = folder.rsplit('/').next().unwrap_or(&folder).to_owned();
                sub.nodes.push(GraphNode {
                    kind: GraphNodeKind::Cluster,
                    path: VaultPath::new(&folder).unwrap_or_else(|_| (*members[0]).clone()),
                    task: None,
                    title,
                    status: None,
                    depth: 0,
                    backlinks: 0,
                    notes: u32::try_from(members.len()).unwrap_or(u32::MAX),
                });
                for m in members {
                    node_of.insert(m, idx);
                }
            }
            direct.sort_by_key(|p| (Reverse(self.link_degree(p).0), *p));
            for p in direct {
                if sub.nodes.len() >= max_nodes {
                    sub.truncated = true;
                    break;
                }
                sub.nodes.push(note_node(p));
                node_of.insert(p, sub.nodes.len() - 1);
            }
        }
        // One pass over every link: the edges between the answer's nodes, and each cluster's
        // links in from outside it (from anywhere in the vault).
        let mut edges: BTreeMap<(usize, usize), u32> = BTreeMap::new();
        for (src, res) in &self.graph.out {
            let from = node_of.get(src).copied();
            for r in res {
                let Some(&to) = r.other_note(src).and_then(|t| node_of.get(t)) else {
                    continue;
                };
                if from == Some(to) {
                    continue;
                }
                if let Some(node) = sub
                    .nodes
                    .get_mut(to)
                    .filter(|n| n.kind == GraphNodeKind::Cluster)
                {
                    node.backlinks = node.backlinks.saturating_add(1);
                }
                if let Some(from) = from {
                    *edges.entry((from, to)).or_insert(0) += 1;
                }
            }
        }
        sub.edges = edges
            .into_iter()
            .map(|((from, to), count)| GraphEdge {
                from,
                to,
                kind: GraphEdgeKind::Link,
                count,
            })
            .collect();
        sub
    }

    /// The clusters an overview keeps (R-3.2.37; review question vault-core-query-index#3/#4,
    /// recommended answer): past `max_nodes`, the most linked folders, in folder order. A
    /// folder is ranked by its links in from outside it (the count its node shows), then by
    /// its notes, then by folder order. Whether any were dropped.
    fn keep_most_linked(
        &self,
        clusters: &mut Vec<(String, Vec<&VaultPath>)>,
        max_nodes: usize,
    ) -> bool {
        if clusters.len() <= max_nodes {
            return false;
        }
        let mut cluster_of: HashMap<&VaultPath, usize> = HashMap::new();
        for (i, (_, members)) in clusters.iter().enumerate() {
            for m in members {
                cluster_of.insert(*m, i);
            }
        }
        // One pass over every link, as for the answer's edges: each cluster's links in from
        // outside it.
        let mut inbound = vec![0_u64; clusters.len()];
        for (src, res) in &self.graph.out {
            let from = cluster_of.get(src).copied();
            for r in res {
                let Some(&to) = r.other_note(src).and_then(|t| cluster_of.get(t)) else {
                    continue;
                };
                if from != Some(to) {
                    inbound[to] += 1;
                }
            }
        }
        let mut ranked: Vec<(Reverse<u64>, Reverse<usize>, usize)> = clusters
            .iter()
            .enumerate()
            .map(|(i, (_, members))| (Reverse(inbound[i]), Reverse(members.len()), i))
            .collect();
        ranked.sort_unstable();
        let mut keep: Vec<usize> = ranked[..max_nodes].iter().map(|&(_, _, i)| i).collect();
        keep.sort_unstable();
        *clusters = keep
            .into_iter()
            .map(|i| std::mem::take(&mut clusters[i]))
            .collect();
        true
    }
}

/// A link naming nothing, borrowed from the index (R-3.2.36): see [`Index::broken_refs_after`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokenRef<'a> {
    /// The note it is written in.
    pub source: &'a VaultPath,
    /// Its position in the note's links.
    pub link: usize,
    /// What kind of link it is.
    pub kind: LinkKind,
    /// Whether it is a markdown link (its target a path relative to its note).
    pub markdown: bool,
    /// Its target as written.
    pub target: &'a str,
}

/// A link naming nothing (R-3.2.36).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrokenLink {
    /// The note it is written in.
    pub source: VaultPath,
    /// Its position in the note's links.
    pub link: usize,
    /// What kind of link it is.
    pub kind: LinkKind,
    /// Whether it is a markdown link (its target a path relative to its note).
    pub markdown: bool,
    /// Its target as written.
    pub target: String,
    /// Its line, from 1.
    pub line: u32,
}
