// SPDX-License-Identifier: AGPL-3.0-or-later
//! The three versions taken apart into atoms, and tasks matched across them (R-3.4.2, R-3.4.3).
//!
//! An atom is a line of the note, with its terminator, except that a top-level frontmatter
//! entry (its key line and continuation lines) is one atom. Task lines and frontmatter entries
//! are *keyed*: they compare equal across versions by their identity (the matched task, the
//! frontmatter key), not by their bytes, so field edits never look like moved lines.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::format::{BlockKind, ParsedNote};
use crate::model::Task;
use crate::paths::VaultPath;

/// What an atom stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    /// A line compared by its bytes.
    Line,
    /// A task line with this identity.
    Task(u32),
    /// A frontmatter entry with this key.
    Field(String),
}

/// A piece of a note.
#[derive(Debug, Clone)]
pub(super) struct Atom<'a> {
    /// The bytes, terminators included.
    pub text: &'a str,
    pub kind: Kind,
    /// Inside the frontmatter (fences included).
    pub in_fm: bool,
    /// The frontmatter's closing line.
    pub fm_close: bool,
    /// A line of a pipe table (R-3.1.69), for placing callouts (R-3.4.13).
    pub in_table: bool,
}

/// One version of the note.
pub(super) struct Doc<'a> {
    pub note: ParsedNote,
    pub atoms: Vec<Atom<'a>>,
    /// The atom each line (0-based) is in.
    pub line_atom: Vec<usize>,
    /// The atom of each task's line.
    pub task_atom: Vec<usize>,
    /// The identity of each task, once matched.
    pub identity: Vec<Option<u32>>,
}

impl<'a> Doc<'a> {
    /// Parses `src`, with frontmatter entries as keyed atoms.
    pub fn new(path: &VaultPath, src: &'a str) -> Self {
        let note = ParsedNote::parse(path.clone(), src);
        let identity = vec![None; note.tasks.len()];
        let mut doc = Self {
            note,
            atoms: Vec::new(),
            line_atom: Vec::new(),
            task_atom: Vec::new(),
            identity,
        };
        doc.atomize(src, true);
        doc
    }

    /// Cuts `src` (the parsed text) into atoms; frontmatter entries are keyed when `fm_keys`.
    pub fn atomize(&mut self, src: &'a str, fm_keys: bool) {
        let lines = self.note.lines().to_vec();
        let mut atoms = Vec::new();
        let mut line_atom = vec![0; lines.len()];
        let fm = self.note.frontmatter.as_ref();
        let fm_end = fm.map_or(0, |f| f.span.end);
        let mut seen_keys = HashSet::new();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            let in_fm = line.start < fm_end;
            let entry = fm.filter(|_| fm_keys && in_fm).and_then(|f| {
                f.keys
                    .iter()
                    .find(|k| k.span.start == line.start && k.span.end > line.start)
            });
            let (end, kind) = match entry {
                Some(k) if seen_keys.insert(k.key.clone()) => {
                    let mut j = i;
                    while j + 1 < lines.len() && lines[j + 1].start < k.span.end {
                        j += 1;
                    }
                    (j, Kind::Field(k.key.clone()))
                }
                _ => (i, Kind::Line),
            };
            for slot in &mut line_atom[i..=end] {
                *slot = atoms.len();
            }
            atoms.push(Atom {
                text: &src[line.start..lines[end].end],
                kind,
                in_fm,
                fm_close: in_fm && lines[end].end == fm_end,
                in_table: false,
            });
            i = end + 1;
        }
        self.task_atom = self
            .note
            .tasks
            .iter()
            .map(|t| {
                usize::try_from(t.location.line)
                    .ok()
                    .and_then(|l| line_atom.get(l.wrapping_sub(1)).copied())
                    .unwrap_or(0)
            })
            .collect();
        for b in &self.note.blocks {
            if b.kind != BlockKind::Table {
                continue;
            }
            let atom = |l: u32| {
                usize::try_from(l)
                    .ok()
                    .and_then(|l| line_atom.get(l.wrapping_sub(1)).copied())
            };
            for l in b.line..=b.last_line {
                if let Some(a) = atom(l) {
                    atoms[a].in_table = true;
                }
            }
        }
        self.atoms = atoms;
        self.line_atom = line_atom;
    }

    /// The atoms of task `t`'s subtree, task line first.
    pub fn subtree(&self, t: usize) -> std::ops::RangeInclusive<usize> {
        let loc = &self.note.tasks[t].location;
        let at = |n: u32| {
            usize::try_from(n)
                .ok()
                .and_then(|l| self.line_atom.get(l.wrapping_sub(1)).copied())
                .unwrap_or(0)
        };
        at(loc.line)..=at(loc.last_line)
    }

    /// The task index for each identity present.
    pub fn by_identity(&self) -> HashMap<u32, usize> {
        self.identity
            .iter()
            .enumerate()
            .filter_map(|(t, id)| Some(((*id)?, t)))
            .collect()
    }

    /// Valid ids that occur on exactly one task, with that task.
    fn unique_ids(&self) -> HashMap<String, usize> {
        let mut count: HashMap<String, (usize, usize)> = HashMap::new();
        for (t, task) in self.note.tasks.iter().enumerate() {
            if let Some(id) = task.id() {
                count.entry(id.as_str().to_owned()).or_insert((t, 0)).1 += 1;
            }
        }
        count
            .into_iter()
            .filter(|(_, (_, n))| *n == 1)
            .map(|(id, (t, _))| (id, t))
            .collect()
    }

    /// The task line's text without its terminator.
    pub fn task_line(&self, t: usize) -> &'a str {
        strip_terminator(self.atoms[self.task_atom[t]].text)
    }
}

/// `text` without its final line terminator.
pub(super) fn strip_terminator(text: &str) -> &str {
    text.strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .or_else(|| text.strip_suffix('\r'))
        .unwrap_or(text)
}

/// The lowercase character bigrams of `s`, sorted.
fn bigrams(s: &str) -> Vec<(char, char)> {
    let c: Vec<char> = s.to_lowercase().chars().collect();
    let mut g: Vec<(char, char)> = c.windows(2).map(|w| (w[0], w[1])).collect();
    g.sort_unstable();
    g
}

/// The Sørensen–Dice coefficient of two sorted bigram lists, in thousandths.
fn dice(a: &[(char, char)], b: &[(char, char)]) -> u32 {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let (mut i, mut j, mut common) = (0, 0, 0usize);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                common += 1;
                i += 1;
                j += 1;
            }
        }
    }
    u32::try_from(2000 * common / (a.len() + b.len())).unwrap_or(1000)
}

/// Similarity of two titles in thousandths: the Sørensen–Dice coefficient of their lowercase
/// character bigrams (R-3.4.3). Equal titles score 1000.
#[cfg(test)]
pub(super) fn similarity(a: &str, b: &str) -> u32 {
    if a == b {
        return 1000;
    }
    dice(&bigrams(a), &bigrams(b))
}

/// The lowest similarity at which two tasks without a shared id are the same task.
pub const SIMILARITY_THRESHOLD: u32 = 600;

/// Matches the tasks of `side` to the base's (R-3.4.3): by `@id`, then by title similarity
/// among the rest. A side task whose id the other side also has (and the base does not) is a
/// task both added, never a look-alike of a base task. Returns, per side task, the base task
/// it is.
fn match_side(base: &Doc<'_>, side: &Doc<'_>, other: &Doc<'_>) -> Vec<Option<usize>> {
    let mut out = vec![None; side.note.tasks.len()];
    let mut base_used = vec![false; base.note.tasks.len()];
    let (base_ids, side_ids, other_ids) =
        (base.unique_ids(), side.unique_ids(), other.unique_ids());
    for (id, &t) in &side_ids {
        if let Some(&b) = base_ids.get(id) {
            out[t] = Some(b);
            base_used[b] = true;
        }
    }
    // A task whose id the other version has elsewhere is that task, never a look-alike.
    let free = |task: &Task, other: &HashMap<String, usize>| {
        task.id().is_none_or(|id| !other.contains_key(id.as_str()))
    };
    let free_b: Vec<usize> = (0..base.note.tasks.len())
        .filter(|&b| !base_used[b] && free(&base.note.tasks[b], &side_ids))
        .collect();
    let free_s: Vec<usize> = (0..side.note.tasks.len())
        .filter(|&s| {
            let st = &side.note.tasks[s];
            out[s].is_none() && free(st, &base_ids) && free(st, &other_ids)
        })
        .collect();
    // Two tasks with different ids are different tasks.
    let compatible = |b: usize, s: usize| match (base.note.tasks[b].id(), side.note.tasks[s].id()) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    };
    // Equal keys first, in order: the identical line, then the same title in the same
    // section, then the same title anywhere (the task moved, or its heading was renamed).
    let keys: [&KeyFn; 3] = [
        &|d, t| (d.task_line(t).to_owned(), None),
        &|d, t| {
            let task = &d.note.tasks[t];
            (task.title.clone(), Some(task.location.heading_path.clone()))
        },
        &|d, t| (d.note.tasks[t].title.clone(), None),
    ];
    for key in keys {
        let mut waiting: HashMap<MatchKey, Vec<usize>> = HashMap::new();
        for &s in free_s.iter().rev() {
            if out[s].is_none() {
                waiting.entry(key(side, s)).or_default().push(s);
            }
        }
        for &b in &free_b {
            if base_used[b] {
                continue;
            }
            let Some(list) = waiting.get_mut(&key(base, b)) else {
                continue;
            };
            if let Some(pos) = list.iter().rposition(|&s| compatible(b, s)) {
                let s = list.remove(pos);
                base_used[b] = true;
                out[s] = Some(b);
            }
        }
    }
    // Then similar titles within the same section, best first. A section with very many
    // changed titles on both versions is left unmatched (its tasks merge as lines).
    let mut regions: HashMap<&[String], (Vec<usize>, Vec<usize>)> = HashMap::new();
    for &b in free_b.iter().filter(|&&b| !base_used[b]) {
        let r = base.note.tasks[b].location.heading_path.as_slice();
        regions.entry(r).or_default().0.push(b);
    }
    for &s in free_s.iter().filter(|&&s| out[s].is_none()) {
        let r = side.note.tasks[s].location.heading_path.as_slice();
        if let Some(e) = regions.get_mut(r) {
            e.1.push(s);
        }
    }
    let mut pairs = Vec::new();
    for (bs, ss) in regions.values() {
        if bs.is_empty() || ss.is_empty() || bs.len() * ss.len() > MAX_SIMILARITY_PAIRS {
            continue;
        }
        let sg: Vec<Vec<(char, char)>> = ss
            .iter()
            .map(|&s| bigrams(&side.note.tasks[s].title))
            .collect();
        for &b in bs {
            let bt = &base.note.tasks[b];
            let bg = bigrams(&bt.title);
            for (&s, g) in ss.iter().zip(&sg) {
                let score = dice(&bg, g);
                if score >= SIMILARITY_THRESHOLD && compatible(b, s) {
                    let distance = bt.location.line.abs_diff(side.note.tasks[s].location.line);
                    pairs.push((Reverse(score), distance, b, s));
                }
            }
        }
    }
    pairs.sort_unstable();
    for (_, _, b, s) in pairs {
        if !base_used[b] && out[s].is_none() {
            base_used[b] = true;
            out[s] = Some(b);
        }
    }
    out
}

/// One version of a note, parsed once so it can be matched against the version before it and
/// the one after it (R-3.3.95: consecutive changes of a note share a version).
pub struct NoteVersion<'a> {
    doc: Doc<'a>,
    src: &'a str,
}

impl<'a> NoteVersion<'a> {
    /// Parses `src` as the note at `path`.
    #[must_use]
    pub fn new(path: &VaultPath, src: &'a str) -> Self {
        Self {
            doc: Doc::new(path, src),
            src,
        }
    }

    /// The parsed note.
    #[must_use]
    pub fn note(&self) -> &ParsedNote {
        &self.doc.note
    }

    /// The text it was parsed from.
    #[must_use]
    pub fn src(&self) -> &'a str {
        self.src
    }
}

/// Per task of `after`, the task of `before` it is (R-3.4.3), matched two-way from versions
/// already parsed: the merge's own matcher against an empty other side, so a sync merge and the
/// activity of a change agree on which task is which.
#[must_use]
pub fn match_versions(before: &NoteVersion<'_>, after: &NoteVersion<'_>) -> Vec<Option<usize>> {
    let none = Doc::new(&before.doc.note.path, "");
    match_side(&before.doc, &after.doc, &none)
}

/// What tasks are grouped by when matching equal keys: a text, and maybe a section.
type MatchKey = (String, Option<Vec<String>>);
type KeyFn = dyn Fn(&Doc<'_>, usize) -> MatchKey;

/// The most base × side pairs of changed task titles compared for similarity in one section.
const MAX_SIMILARITY_PAIRS: usize = 40_000;

/// Gives every task an identity: base tasks their index, side tasks the base task they match,
/// and tasks both sides added with the same `@id` a shared new identity. Tasks left without
/// one are compared as plain lines.
pub(super) fn identify(docs: &mut [Doc<'_>; 3]) {
    let nb = docs[0].note.tasks.len();
    docs[0].identity = (0..nb).map(|t| u32::try_from(t).ok()).collect();
    for d in 1..3 {
        let m = match_side(&docs[0], &docs[d], &docs[3 - d]);
        docs[d].identity = m
            .into_iter()
            .map(|b| b.and_then(|b| u32::try_from(b).ok()))
            .collect();
    }
    let (lids, rids) = (docs[1].unique_ids(), docs[2].unique_ids());
    let mut shared: Vec<(&String, usize, usize)> = lids
        .iter()
        .filter_map(|(id, &l)| Some((id, l, *rids.get(id)?)))
        .filter(|(_, l, r)| docs[1].identity[*l].is_none() && docs[2].identity[*r].is_none())
        .collect();
    shared.sort_unstable();
    let shared: Vec<(usize, usize)> = shared.into_iter().map(|(_, l, r)| (l, r)).collect();
    for (next, (l, r)) in (nb..).zip(shared) {
        let id = u32::try_from(next).ok();
        docs[1].identity[l] = id;
        docs[2].identity[r] = id;
    }
    for d in docs.iter_mut() {
        for (t, id) in d.identity.iter().enumerate() {
            if let Some(id) = id {
                d.atoms[d.task_atom[t]].kind = Kind::Task(*id);
            }
        }
    }
}
