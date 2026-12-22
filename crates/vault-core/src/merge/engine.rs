// SPDX-License-Identifier: AGPL-3.0-or-later
//! The merge proper: plan which atoms of which version make up the result, then write it
//! (R-3.4.9 to R-3.4.13).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use super::doc::{Doc, Kind, identify, strip_terminator};
use super::task::{Clock, TaskOutcome, merge_line};
use super::{
    ConflictInfo, ConflictKind, DroppedDuplicate, KeptEdit, MergeContext, MergeResult, MergeStats,
    Side,
};
use crate::diff::{Chunk, diff3, matches};
use crate::format::parse_task_line;
use crate::model::TaskStatus;

const BASE: usize = 0;
const LOCAL: usize = 1;
const REMOTE: usize = 2;

/// An atom of one version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Src {
    doc: usize,
    atom: usize,
}

/// Local text kept in place and remote text to quote beside it.
#[derive(Debug, Clone)]
struct Callout {
    kind: ConflictKind,
    /// Leave out keyed atoms that are in the result anyway (for line clashes; a field clash
    /// quotes the remote entry itself).
    skip_emitted: bool,
    local: Vec<Src>,
    remote: Vec<Src>,
}

#[derive(Debug, Clone)]
enum Item {
    Atom(Src),
    Callout(Callout),
}

#[derive(Hash, PartialEq, Eq)]
enum Interned<'a> {
    Line(std::borrow::Cow<'a, str>),
    Task(u32),
    Field(&'a str),
}

struct Engine<'a, 'c> {
    docs: [Doc<'a>; 3],
    /// The interned id of every atom.
    ids: [Vec<u32>; 3],
    /// Atoms taken out before the diff (recurrence duplicates).
    removed: [Vec<bool>; 3],
    /// Ids of the keyed atoms each version has.
    present: [HashSet<u32>; 3],
    /// Per version, the task of each identity.
    tasks: [HashMap<u32, usize>; 3],
    /// Per version, the atom of each frontmatter key.
    fields: [HashMap<String, usize>; 3],
    ctx: &'c MergeContext,
    plan: Vec<Item>,
    /// Callouts that belong after the frontmatter.
    fm_callouts: Vec<Callout>,
    kept_edits: Vec<KeptEdit>,
    dropped: Vec<DroppedDuplicate>,
    stats: MergeStats,
}

/// Merges three versions that differ (both sides changed something).
pub(super) fn merge(base: &str, local: &str, remote: &str, ctx: &MergeContext) -> MergeResult {
    let srcs = [base, local, remote];
    let mut docs = srcs.map(|s| Doc::new(&ctx.path, s));
    let fm_keys = docs.iter().all(|d| {
        d.note
            .frontmatter
            .as_ref()
            .is_none_or(|f| f.error.is_none())
    });
    if !fm_keys {
        for (d, s) in docs.iter_mut().zip(srcs) {
            d.atomize(s, false);
        }
    }
    identify(&mut docs);
    let mut table: HashMap<Interned<'_>, u32> = HashMap::new();
    let mut ids: [Vec<u32>; 3] = Default::default();
    for (d, doc) in docs.iter().enumerate() {
        for (i, a) in doc.atoms.iter().enumerate() {
            let key = match &a.kind {
                Kind::Line => Interned::Line(line_key(doc, i)),
                Kind::Task(k) => Interned::Task(*k),
                Kind::Field(f) => Interned::Field(f.as_str()),
            };
            let next = u32::try_from(table.len()).unwrap_or(u32::MAX);
            ids[d].push(*table.entry(key).or_insert(next));
        }
    }
    drop(table);
    let removed = docs.each_ref().map(|d| vec![false; d.atoms.len()]);
    let tasks = docs.each_ref().map(Doc::by_identity);
    let fields = docs.each_ref().map(|d| {
        d.atoms
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                Kind::Field(f) => Some((f.clone(), i)),
                _ => None,
            })
            .collect()
    });
    let mut e = Engine {
        docs,
        ids,
        removed,
        present: Default::default(),
        tasks,
        fields,
        ctx,
        plan: Vec::new(),
        fm_callouts: Vec::new(),
        kept_edits: Vec::new(),
        dropped: Vec::new(),
        stats: MergeStats::default(),
    };
    e.dedup_recurrences();
    for d in 0..3 {
        e.present[d] = (0..e.docs[d].atoms.len())
            .filter(|&a| !e.removed[d][a] && e.docs[d].atoms[a].kind != Kind::Line)
            .map(|a| e.ids[d][a])
            .collect();
    }
    let seqs: [Vec<Src>; 3] = std::array::from_fn(|doc| {
        (0..e.docs[doc].atoms.len())
            .filter(|&atom| !e.removed[doc][atom])
            .map(|atom| Src { doc, atom })
            .collect()
    });
    e.merge_lists(&seqs[BASE], &seqs[LOCAL], &seqs[REMOTE]);
    e.write()
}

impl<'a> Engine<'a, '_> {
    fn id(&self, s: Src) -> u32 {
        self.ids[s.doc][s.atom]
    }

    fn text(&self, s: Src) -> &'a str {
        self.docs[s.doc].atoms[s.atom].text
    }

    fn keyed(&self, s: Src) -> bool {
        self.docs[s.doc].atoms[s.atom].kind != Kind::Line
    }

    fn ids_of(&self, list: &[Src]) -> Vec<u32> {
        list.iter().map(|&s| self.id(s)).collect()
    }

    fn texts(&self, list: &[Src]) -> String {
        list.iter().map(|&s| self.text(s)).collect()
    }

    fn push(&mut self, list: &[Src]) {
        self.plan.extend(list.iter().map(|&s| Item::Atom(s)));
    }

    /// Two open tasks only one side added each, carrying the same `@prev`: the one with the
    /// higher id is taken out before the diff (R-3.4.12).
    fn dedup_recurrences(&mut self) {
        let mut groups: BTreeMap<String, Vec<(String, usize, usize)>> = BTreeMap::new();
        for doc in [LOCAL, REMOTE] {
            let d = &self.docs[doc];
            for (t, task) in d.note.tasks.iter().enumerate() {
                if d.identity[t].is_some() || task.status != TaskStatus::Open {
                    continue;
                }
                if let (Some(prev), Some(id)) = (task.prev(), task.id()) {
                    groups.entry(prev.as_str().to_owned()).or_default().push((
                        id.as_str().to_owned(),
                        doc,
                        t,
                    ));
                }
            }
        }
        for (prev, mut group) in groups {
            group.sort();
            let Some((kept, keep_doc, _)) = group.first().cloned() else {
                continue;
            };
            for (id, doc, t) in group {
                if doc == keep_doc {
                    continue;
                }
                let range = self.docs[doc].subtree(t);
                let text = range
                    .clone()
                    .map(|a| self.docs[doc].atoms[a].text)
                    .collect();
                for a in range {
                    self.removed[doc][a] = true;
                }
                self.dropped.push(DroppedDuplicate {
                    prev: prev.clone(),
                    kept: kept.clone(),
                    dropped: id,
                    text,
                });
            }
        }
    }

    /// Diffs three atom lists and plans each chunk.
    fn merge_lists(&mut self, bs: &[Src], ls: &[Src], rs: &[Src]) {
        let chunks = diff3(&self.ids_of(bs), &self.ids_of(ls), &self.ids_of(rs));
        for chunk in chunks {
            match chunk {
                Chunk::Stable(at_b, at_l, at_r) => self.push_aligned(bs[at_b], ls[at_l], rs[at_r]),
                Chunk::Unstable {
                    base,
                    local,
                    remote,
                } => self.resolve(&bs[base], &ls[local], &rs[remote]),
            }
        }
    }

    /// An atom all three have: the side that changed its bytes (a task's terminator).
    fn push_aligned(&mut self, b: Src, l: Src, r: Src) {
        let pick = if self.text(l) == self.text(b) { r } else { l };
        self.plan.push(Item::Atom(pick));
    }

    /// Whether `side` leaves the base stretch `b` as it was. A keyed atom the other side
    /// deleted counts as changed when its text was edited, so the edit is kept (R-3.4.9).
    fn same(&self, side: &[Src], b: &[Src], other: usize) -> bool {
        side.len() == b.len()
            && side.iter().zip(b).all(|(&s, &x)| {
                self.id(s) == self.id(x)
                    && (!self.keyed(s)
                        || self.present[other].contains(&self.id(s))
                        || self.text(s) == self.text(x))
            })
    }

    fn resolve(&mut self, b: &[Src], l: &[Src], r: &[Src]) {
        let (same_l, same_r) = (self.same(l, b, REMOTE), self.same(r, b, LOCAL));
        if same_l && same_r {
            for i in 0..b.len() {
                self.push_aligned(b[i], l[i], r[i]);
            }
        } else if same_l {
            self.stats.remote_hunks += 1;
            let r = self.without_stale(r, REMOTE, LOCAL);
            self.push(&r);
        } else if same_r {
            self.stats.local_hunks += 1;
            let l = self.without_stale(l, LOCAL, REMOTE);
            self.push(&l);
        } else if self.ids_of(l) == self.ids_of(r) {
            self.stats.identical_hunks += 1;
            self.push(l);
        } else {
            self.clash(b, l, r);
        }
    }

    /// Both sides changed the stretch differently.
    fn clash(&mut self, b: &[Src], l: &[Src], r: &[Src]) {
        let [rescued_l, stale_l, rest_l] = self.split_deleted(l, LOCAL, REMOTE);
        let [rescued_r, stale_r, rest_r] = self.split_deleted(r, REMOTE, LOCAL);
        if [&rescued_l, &stale_l, &rescued_r, &stale_r]
            .iter()
            .any(|list| !list.is_empty())
        {
            // Keyed atoms the other side deleted: kept where this side edited them, dropped
            // where it did not (R-3.4.9, R-3.4.11); the rest is merged as an ordinary stretch.
            // A rescued task replaces its whole base subtree. A deletion that stands removes only
            // the deleted task's own line: the lines under it are merged as ordinary lines, so
            // what the deleting side kept or edited there survives (R-3.4.14).
            let ids = |lists: [&Vec<Src>; 2]| -> HashSet<u32> {
                lists
                    .into_iter()
                    .flatten()
                    .filter(|&&s| self.keyed(s))
                    .map(|&s| self.id(s))
                    .collect()
            };
            let rescued_ids = ids([&rescued_l, &rescued_r]);
            let stale_ids = ids([&stale_l, &stale_r]);
            let mut rest_b = self.without_subtrees(b, &rescued_ids, &stale_ids);
            let gone_b = self.gone_under_stale(&stale_l, &stale_r);
            rest_b.retain(|s| !gone_b.contains(&s.atom));
            for (list, deleted_by) in [(&rescued_l, Side::Remote), (&rescued_r, Side::Local)] {
                if !list.is_empty() {
                    self.kept_edits.push(KeptEdit {
                        deleted_by,
                        text: self.texts(list),
                    });
                    self.push(list);
                }
            }
            self.merge_lists(&rest_b, &rest_l, &rest_r);
            return;
        }
        if l.is_empty() || r.is_empty() {
            // One side deleted the stretch: of the other side's text, only what it changed or
            // inserted is kept; the base lines it left alone stay deleted (R-3.4.9).
            let (kept, deleted_by) = if l.is_empty() {
                (r, Side::Local)
            } else {
                (l, Side::Remote)
            };
            let matched: HashSet<usize> = matches(&self.ids_of(b), &self.ids_of(kept))
                .into_iter()
                .map(|(_, j)| j)
                .collect();
            let changed: Vec<Src> = kept
                .iter()
                .enumerate()
                .filter(|(j, _)| !matched.contains(j))
                .map(|(_, &s)| s)
                .collect();
            if !changed.is_empty() && matched.len() < b.len() {
                self.kept_edits.push(KeptEdit {
                    deleted_by,
                    text: self.texts(&changed),
                });
            }
            self.push(&changed);
            return;
        }
        let (il, ir) = (self.ids_of(l), self.ids_of(r));
        let prefix = il.iter().zip(&ir).take_while(|(x, y)| x == y).count();
        let suffix = il[prefix..]
            .iter()
            .rev()
            .zip(ir[prefix..].iter().rev())
            .take_while(|(x, y)| x == y)
            .count();
        let (lm, rm) = (&l[prefix..l.len() - suffix], &r[prefix..r.len() - suffix]);
        self.push(&l[..prefix]);
        if lm.is_empty() || rm.is_empty() || b.is_empty() || self.distinct_fields(lm, rm) {
            // Nothing to choose between: one side's text holds the other's, both only
            // inserted, or both changed different frontmatter keys. Both are kept, in an order
            // that does not depend on which is local.
            self.stats.unions += 1;
            let (first, second) = if self.texts(lm) <= self.texts(rm) {
                (lm, rm)
            } else {
                (rm, lm)
            };
            self.push(first);
            self.push(second);
        } else {
            let in_fm = b
                .iter()
                .chain(l)
                .chain(r)
                .any(|a| self.docs[a.doc].atoms[a.atom].in_fm);
            self.push(lm);
            let kind = if in_fm {
                ConflictKind::Frontmatter
            } else {
                ConflictKind::Text
            };
            let callout = Callout {
                kind,
                skip_emitted: true,
                local: lm.to_vec(),
                remote: rm.to_vec(),
            };
            if in_fm {
                self.fm_callouts.push(callout);
            } else {
                self.plan.push(Item::Callout(callout));
            }
        }
        self.push(&l[l.len() - suffix..]);
    }

    /// Whether both lists are only frontmatter entries, with no key in both (R-3.4.11).
    fn distinct_fields(&self, a: &[Src], b: &[Src]) -> bool {
        let field = |s: &Src| match &self.docs[s.doc].atoms[s.atom].kind {
            Kind::Field(f) => Some(f.as_str()),
            _ => None,
        };
        let keys_a: Option<HashSet<&str>> = a.iter().map(field).collect();
        let keys_b: Option<HashSet<&str>> = b.iter().map(field).collect();
        matches!((keys_a, keys_b), (Some(x), Some(y)) if x.is_disjoint(&y))
    }

    /// Whether the keyed atom `s` of `side` is one `other` deleted from the base: `Some(true)`
    /// when `side` edited it (its subtree, for a task), `Some(false)` when it did not.
    fn deleted_by_other(&self, s: Src, side: usize, other: usize) -> Option<bool> {
        let id = self.id(s);
        if !self.keyed(s) || self.present[other].contains(&id) || !self.present[BASE].contains(&id)
        {
            return None;
        }
        match &self.docs[side].atoms[s.atom].kind {
            Kind::Task(k) => {
                let (&st, &bt) = (self.tasks[side].get(k)?, self.tasks[BASE].get(k)?);
                Some(self.subtree_text(side, st) != self.subtree_text(BASE, bt))
            }
            Kind::Field(f) => {
                let &a = self.fields[BASE].get(f)?;
                Some(self.docs[BASE].atoms[a].text != self.text(s))
            }
            Kind::Line => None,
        }
    }

    /// Splits `list` into the subtrees of tasks (and frontmatter entries) that `other`
    /// deleted while `side` edited them, which are kept (R-3.4.9), those `other` deleted and
    /// `side` left as they were, whose deletion stands, and the rest.
    fn split_deleted(&self, list: &[Src], side: usize, other: usize) -> [Vec<Src>; 3] {
        let d = &self.docs[side];
        let mut rescued: Vec<std::ops::RangeInclusive<usize>> = Vec::new();
        let mut stale: Vec<std::ops::RangeInclusive<usize>> = Vec::new();
        for &s in list {
            let Some(edited) = self.deleted_by_other(s, side, other) else {
                continue;
            };
            let range = match &d.atoms[s.atom].kind {
                Kind::Task(k) if edited => {
                    // Keep the outermost deleted ancestor with it, so the task keeps its place
                    // in the outline.
                    let mut t = self.tasks[side][k];
                    while let Some(p) = d.note.tasks[t].parent {
                        let pa = Src {
                            doc: side,
                            atom: d.task_atom[p],
                        };
                        let gone = d.identity[p]
                            .is_some_and(|_| !self.present[other].contains(&self.id(pa)));
                        if gone && list.contains(&pa) {
                            t = p;
                        } else {
                            break;
                        }
                    }
                    d.subtree(t)
                }
                Kind::Task(k) => {
                    // A deletion that stands: the task's line, and of the lines under it, which
                    // `side` left as they were, those `other` no longer has anywhere (so a
                    // subtree `side` only moved does not come back, R-3.4.9). The lines `other`
                    // kept merge as any other lines (R-3.4.14).
                    for a in self.gone_under(side, self.tasks[side][k], other) {
                        stale.push(a..=a);
                    }
                    s.atom..=s.atom
                }
                Kind::Field(_) | Kind::Line => s.atom..=s.atom,
            };
            if edited {
                rescued.push(range);
            } else {
                stale.push(range);
            }
        }
        let mut out: [Vec<Src>; 3] = Default::default();
        for &s in list {
            let at = |ranges: &[std::ops::RangeInclusive<usize>]| {
                ranges.iter().any(|r| r.contains(&s.atom))
            };
            let slot = if at(&rescued) {
                0
            } else if at(&stale) {
                1
            } else {
                2
            };
            out[slot].push(s);
        }
        out
    }

    /// `list`, a stretch only `side` changed, without the tasks `other` deleted and `side` only
    /// moved, unedited (and the lines under them `other` has nowhere): the deletion stands
    /// (R-3.4.9). Elsewhere `side` left the base as it was, so such a task here is a moved copy.
    fn without_stale(&self, list: &[Src], side: usize, other: usize) -> Vec<Src> {
        let [_, stale, _] = self.split_deleted(list, side, other);
        list.iter()
            .copied()
            .filter(|s| !stale.contains(s))
            .collect()
    }

    /// The base atoms under the stale tasks of `stale_l` and `stale_r` (from
    /// [`Self::split_deleted`]) that the deleting side has nowhere: they go with the task.
    fn gone_under_stale(&self, stale_l: &[Src], stale_r: &[Src]) -> HashSet<usize> {
        let mut gone = HashSet::new();
        for (list, other) in [(stale_l, REMOTE), (stale_r, LOCAL)] {
            for s in list {
                if let Kind::Task(k) = &self.docs[s.doc].atoms[s.atom].kind
                    && let Some(&bt) = self.tasks[BASE].get(k)
                {
                    gone.extend(self.gone_under(BASE, bt, other));
                }
            }
        }
        gone
    }

    /// The atoms under task `task` of `doc` (its own line excluded) that `other` has nowhere.
    fn gone_under(&self, doc: usize, task: usize, other: usize) -> Vec<usize> {
        let kept: HashSet<u32> = (0..self.docs[other].atoms.len())
            .filter(|&a| !self.removed[other][a])
            .map(|a| self.ids[other][a])
            .collect();
        let range = self.docs[doc].subtree(task);
        let own = *range.start();
        range
            .filter(|&a| a != own && !kept.contains(&self.ids[doc][a]))
            .collect()
    }

    fn subtree_text(&self, doc: usize, task: usize) -> String {
        let d = &self.docs[doc];
        d.subtree(task).map(|a| d.atoms[a].text).collect()
    }

    /// `b` without the base subtrees of the keyed atoms in `subtrees` and without the base atoms
    /// in `atoms` (their lines only).
    fn without_subtrees(
        &self,
        b: &[Src],
        subtrees: &HashSet<u32>,
        atoms: &HashSet<u32>,
    ) -> Vec<Src> {
        let d = &self.docs[BASE];
        let ranges: Vec<std::ops::RangeInclusive<usize>> = b
            .iter()
            .filter(|&&s| self.keyed(s))
            .filter_map(|&s| match &d.atoms[s.atom].kind {
                Kind::Task(k) if subtrees.contains(&self.id(s)) => {
                    Some(d.subtree(self.tasks[BASE][k]))
                }
                _ if subtrees.contains(&self.id(s)) || atoms.contains(&self.id(s)) => {
                    Some(s.atom..=s.atom)
                }
                _ => None,
            })
            .collect();
        b.iter()
            .copied()
            .filter(|s| !ranges.iter().any(|r| r.contains(&s.atom)))
            .collect()
    }

    fn task_name(&self, k: u32) -> String {
        [LOCAL, REMOTE, BASE]
            .iter()
            .find_map(|&d| {
                let t = &self.docs[d].note.tasks[*self.tasks[d].get(&k)?];
                Some(
                    t.id()
                        .map_or_else(|| t.title.clone(), |id| id.as_str().to_owned()),
                )
            })
            .unwrap_or_default()
    }

    /// The merged line of task `k` (R-3.4.4).
    fn task_outcome(&self, k: u32) -> TaskOutcome {
        let line = |d: usize| self.tasks[d].get(&k).map(|&t| self.docs[d].task_line(t));
        let clock = Clock {
            local: self.ctx.local.at,
            remote: self.ctx.remote.at,
        };
        match (line(BASE), line(LOCAL), line(REMOTE)) {
            (b, Some(l), Some(r)) => merge_line(b, l, r, clock, &self.task_name(k)),
            (b, l, r) => TaskOutcome {
                line: l.or(r).or(b).unwrap_or_default().to_owned(),
                resolutions: Vec::new(),
                conflict: None,
            },
        }
    }

    /// The merged entry for frontmatter key `f`, and whether both sides changed it
    /// differently (R-3.4.11).
    fn field_outcome(&self, key: &str) -> (&'a str, Option<(Src, Src)>) {
        let at = |doc: usize| self.fields[doc].get(key).map(|&atom| Src { doc, atom });
        let (base, local, remote) = (at(BASE), at(LOCAL), at(REMOTE));
        let base_text = base.map(|s| self.text(s));
        match (local, remote) {
            (Some(local), Some(remote)) => {
                let (lt, rt) = (self.text(local), self.text(remote));
                if lt == rt || base_text == Some(rt) {
                    (lt, None)
                } else if base_text == Some(lt) {
                    (rt, None)
                } else {
                    (lt, Some((local, remote)))
                }
            }
            (local, remote) => {
                let text = local.or(remote).or(base).map_or("", |s| self.text(s));
                (text, None)
            }
        }
    }

    fn label(&self) -> String {
        let actor: String = self
            .ctx
            .remote
            .actor
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let at = self
            .ctx
            .remote
            .at
            .to_zoned_datetime(self.ctx.time_zone.clone())
            .strftime("%Y-%m-%d %H:%M");
        format!("Remote version — {actor}, {at}")
    }

    /// Moves each callout planned between a table's rows to after the table's last line
    /// (R-3.4.13; docs/proposals/visual-tables.md §Q7 (a), assumed 2026-12-02, not confirmed): a
    /// quote line between rows would end the table, and the rows below it would be text. Decided
    /// on the merged sequence, not on each line's own version (rows either side added after the
    /// table's end in its version are still the table's): a callout waits while table lines are
    /// written, and goes before the first line that is no table line, or at the end.
    fn callouts_after_tables(&self, plan: Vec<Item>) -> Vec<Item> {
        let mut out = Vec::with_capacity(plan.len());
        let mut held = Vec::new();
        // The last atom written is a table line.
        let mut open = false;
        for item in plan {
            match item {
                Item::Callout(_) if open => held.push(item),
                Item::Callout(_) => out.push(item),
                Item::Atom(s) => {
                    open = self.docs[s.doc].atoms[s.atom].in_table;
                    if !open {
                        out.append(&mut held);
                    }
                    out.push(item);
                }
            }
        }
        out.append(&mut held);
        out
    }

    /// Writes the planned result.
    fn write(mut self) -> MergeResult {
        let emitted: HashSet<u32> = self
            .plan
            .iter()
            .filter_map(|i| match i {
                Item::Atom(s) if self.keyed(*s) => Some(self.id(*s)),
                _ => None,
            })
            .collect();
        let mut w = Writer {
            label: self.label(),
            emitted,
            pending_fm: std::mem::take(&mut self.fm_callouts),
            ..Writer::default()
        };
        let plan = std::mem::take(&mut self.plan);
        let plan = self.callouts_after_tables(plan);
        for item in &plan {
            match item {
                Item::Atom(s) => w.atom(&self, *s),
                Item::Callout(c) => w.callout(&self, c),
            }
        }
        for c in std::mem::take(&mut w.pending_fm) {
            w.callout(&self, &c);
        }
        // A callout is separated when the blank line after its last quote line is one the
        // writer added.
        let mut conflicts = w.conflicts;
        for c in &mut conflicts {
            let quote = split_lines(&c.remote).len().max(1);
            let after = c.line + u32::try_from(quote).unwrap_or(u32::MAX - c.line) + 1;
            c.separated = w.out.separators.contains(&after);
        }
        MergeResult {
            text: w.out.text,
            conflicts,
            resolutions: w.resolutions,
            kept_edits: self.kept_edits,
            dropped_duplicates: self.dropped,
            stats: self.stats,
        }
    }
}

/// Writing state.
#[derive(Default)]
struct Writer {
    out: Out,
    label: String,
    /// Keyed atoms the plan places outside callouts.
    emitted: HashSet<u32>,
    /// Frontmatter callouts, written after the frontmatter's closing line.
    pending_fm: Vec<Callout>,
    conflicts: Vec<ConflictInfo>,
    resolutions: Vec<super::FieldResolution>,
    /// Merged lines of the tasks written so far.
    tasks: HashMap<u32, String>,
    /// Frontmatter keys written so far.
    fields: HashSet<String>,
}

impl Writer {
    fn atom(&mut self, e: &Engine<'_, '_>, s: Src) {
        let atom = &e.docs[s.doc].atoms[s.atom];
        match &atom.kind {
            Kind::Line => self.out.push(atom.text),
            Kind::Task(k) => {
                let term = &atom.text[strip_terminator(atom.text).len()..];
                if let Some(line) = self.tasks.get(k) {
                    self.out.push(&format!("{line}{term}"));
                    return;
                }
                let o = e.task_outcome(*k);
                self.out.push(&format!("{}{term}", o.line));
                self.resolutions.extend(o.resolutions);
                if let Some(remote) = &o.conflict {
                    let indent = content_indent(&o.line);
                    let start = self
                        .out
                        .callout(&indent, &self.label, &[remote.trim_start()]);
                    self.conflicts.push(ConflictInfo {
                        kind: ConflictKind::Title,
                        line: start,
                        local: o.line.clone(),
                        remote: remote.clone(),
                        separated: false,
                    });
                }
                self.tasks.insert(*k, o.line);
            }
            Kind::Field(f) => {
                let (text, clash) = e.field_outcome(f);
                self.out.push(text);
                if let Some((l, r)) = clash.filter(|_| self.fields.insert(f.clone())) {
                    self.pending_fm.push(Callout {
                        kind: ConflictKind::Frontmatter,
                        skip_emitted: false,
                        local: vec![l],
                        remote: vec![r],
                    });
                }
            }
        }
        if atom.fm_close {
            for c in std::mem::take(&mut self.pending_fm) {
                self.callout(e, &c);
            }
        }
    }

    /// Quotes the remote atoms of `c` in a callout after the local text (R-3.4.13). Keyed atoms
    /// that are in the result anyway are left out (their text was merged into it); a task
    /// that is nowhere else (the remote side moved it into the clash) is written as a task,
    /// with its subtree, before the callout. Writes nothing if only blank lines are left.
    fn callout(&mut self, e: &Engine<'_, '_>, c: &Callout) {
        let mut quoted = String::new();
        let mut pulled: Vec<Src> = Vec::new();
        let mut subtree: Option<std::ops::RangeInclusive<usize>> = None;
        for &s in &c.remote {
            let id = e.id(s);
            let elsewhere = e.keyed(s) && (self.emitted.contains(&id));
            if subtree.as_ref().is_some_and(|r| r.contains(&s.atom)) {
                if !elsewhere {
                    pulled.push(s);
                }
                continue;
            }
            match &e.docs[s.doc].atoms[s.atom].kind {
                Kind::Task(k) if !elsewhere => {
                    if !self.tasks.contains_key(k) {
                        subtree = Some(e.docs[s.doc].subtree(e.tasks[s.doc][k]));
                        pulled.push(s);
                    }
                }
                _ if elsewhere && c.skip_emitted => {}
                Kind::Field(f) if !elsewhere => quoted.push_str(e.field_outcome(f).0),
                _ => quoted.push_str(e.text(s)),
            }
        }
        for s in pulled {
            self.atom(e, s);
        }
        let lines: Vec<&str> = split_lines(&quoted);
        if lines.iter().all(|l| l.trim().is_empty()) {
            return;
        }
        let start = self.out.callout("", &self.label, &lines);
        self.conflicts.push(ConflictInfo {
            kind: c.kind,
            line: start,
            local: e.texts(&c.local),
            remote: quoted,
            separated: false,
        });
    }
}

/// What a line compares by: its bytes, except that a last line without terminator compares
/// as if it ended like the line before it, so appending to a file that lacks a final newline
/// is not a change of its last line.
fn line_key<'a>(doc: &Doc<'a>, i: usize) -> std::borrow::Cow<'a, str> {
    let text = doc.atoms[i].text;
    if i + 1 != doc.atoms.len() || strip_terminator(text).len() != text.len() || text.is_empty() {
        return std::borrow::Cow::Borrowed(text);
    }
    let term = i
        .checked_sub(1)
        .map(|p| doc.atoms[p].text)
        .map_or("\n", |p| &p[strip_terminator(p).len()..]);
    let term = if term.is_empty() { "\n" } else { term };
    std::borrow::Cow::Owned(format!("{text}{term}"))
}

/// The lines of `text` without terminators.
pub(super) fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
        lines.push(&rest[..end]);
        let mut next = end;
        if rest[end..].starts_with("\r\n") {
            next += 2;
        } else if end < rest.len() {
            next += 1;
        }
        rest = &rest[next..];
    }
    lines
}

/// The indentation of a task line's content: its indent, then spaces for the marker.
fn content_indent(line: &str) -> String {
    let Some(tl) = parse_task_line(line) else {
        return String::new();
    };
    line[..tl.checkbox - 1]
        .chars()
        .map(|c| if c == '\t' { '\t' } else { ' ' })
        .collect()
}

/// The text being written.
#[derive(Default)]
struct Out {
    text: String,
    /// A callout was just written: the next non-blank line gets a blank line before it, so it
    /// is not read as part of the quote.
    after_callout: bool,
    /// The 1-based lines of the blank lines written after a callout to end its quote.
    separators: Vec<u32>,
}

impl Out {
    /// Ends the last line if it has no terminator, without joining a lone CR with a
    /// following LF.
    fn end_line(&mut self, next: &str) {
        if self.text.is_empty() || self.text.ends_with('\n') {
            return;
        }
        if self.text.ends_with('\r') {
            if next.starts_with('\n') {
                self.text.push('\n');
            }
            return;
        }
        self.text.push('\n');
    }

    fn push(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        self.end_line(s);
        if self.after_callout {
            self.after_callout = false;
            let first = split_lines(s).first().copied().unwrap_or_default();
            if !first.trim().is_empty() {
                self.separate();
            }
        }
        self.text.push_str(s);
    }

    /// Writes the blank line that ends a callout's quote.
    fn separate(&mut self) {
        self.separators.push(line_count(&self.text) + 1);
        self.text.push('\n');
    }

    /// Writes a conflict callout (R-3.4.13) and returns its 1-based line.
    fn callout(&mut self, indent: &str, label: &str, lines: &[&str]) -> u32 {
        self.end_line(">");
        if self.after_callout {
            self.separate();
        }
        let line = line_count(&self.text) + 1;
        let _ = writeln!(self.text, "{indent}> [!conflict] {label}");
        for l in lines {
            if l.is_empty() {
                let _ = writeln!(self.text, "{indent}>");
            } else {
                let _ = writeln!(self.text, "{indent}> {l}");
            }
        }
        self.after_callout = true;
        line
    }
}

/// The number of complete lines in `text` (LF, CRLF or a lone CR each end one).
fn line_count(text: &str) -> u32 {
    let b = text.as_bytes();
    let n = b
        .iter()
        .enumerate()
        .filter(|&(i, &c)| c == b'\n' || (c == b'\r' && b.get(i + 1) != Some(&b'\n')))
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}
