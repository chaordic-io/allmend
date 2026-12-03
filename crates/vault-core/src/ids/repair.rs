// SPDX-License-Identifier: AGPL-3.0-or-later
//! Uniqueness check and duplicate repair across a vault's notes (R-3.1.30).

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{IdError, IdGen, NoteId, TaskId};
use crate::format::{Edit, ParsedNote};
use crate::model::{KnownKey, LinkKind, Span};
use crate::paths::VaultPath;

/// What carries an id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum IdOwner {
    /// The note itself, through its frontmatter `id`.
    Note,
    /// A task, by its index in the note's task list.
    Task {
        /// Index into [`ParsedNote::tasks`].
        index: usize,
    },
}

/// One place an id is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdOccurrence {
    /// The note.
    pub path: VaultPath,
    /// The note or the task.
    pub owner: IdOwner,
    /// The `@id(...)` token, or the frontmatter `id` line(s).
    pub span: Span,
}

/// An id written in more than one place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateId {
    /// The id.
    pub id: String,
    /// Every place, in path order then document order; the first keeps the id.
    pub occurrences: Vec<IdOccurrence>,
}

/// One id replaced by repair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdChange {
    /// The note or task that gets the new id.
    pub owner: IdOwner,
    /// The duplicate id it had.
    pub old: String,
    /// Its new id.
    pub new: String,
}

/// The edits that repair one note's duplicate ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdRepair {
    /// The note to edit.
    pub path: VaultPath,
    /// Span edits against the note's current text.
    pub edits: Vec<Edit>,
    /// What changed, in the order of `edits`.
    pub changes: Vec<IdChange>,
}

fn ordered<'a>(notes: impl IntoIterator<Item = &'a ParsedNote>) -> Vec<&'a ParsedNote> {
    let mut v: Vec<&ParsedNote> = notes.into_iter().collect();
    v.sort_by(|a, b| a.path.cmp(&b.path));
    v
}

/// Every valid id written in the notes, in path order then document order (the note's own id
/// before its tasks'). Only a task's first `@id` token counts.
fn occurrences(notes: &[&ParsedNote]) -> Vec<(String, IdOccurrence)> {
    let mut out = Vec::new();
    for note in notes {
        if let Some(fm) = &note.frontmatter
            && let Some(id) = fm.id()
            && let Some(entry) = fm.key_entry("id")
        {
            out.push((
                id.as_str().to_owned(),
                IdOccurrence {
                    path: note.path.clone(),
                    owner: IdOwner::Note,
                    span: entry.span,
                },
            ));
        }
        for (index, task) in note.tasks.iter().enumerate() {
            let Some(token) = task.token(KnownKey::Id.as_str()) else {
                continue;
            };
            if task.id().is_some() {
                out.push((
                    token.value.clone().unwrap_or_default(),
                    IdOccurrence {
                        path: note.path.clone(),
                        owner: IdOwner::Task { index },
                        span: token.span,
                    },
                ));
            }
        }
    }
    out
}

/// Every id a new id must avoid (R-3.1.29, R-3.1.30, R-3.1.42): every `@id` and `@prev` token
/// value (a task's second `@id` too), every `@blocked-by` value, trimmed (R-3.1.70: a new task
/// must never become a missing blocker's task), the frontmatter `id` as written, and every
/// `[[@...]]` target. The one definition behind both id generation and duplicate repair.
pub fn taken_ids<'a>(notes: impl IntoIterator<Item = &'a ParsedNote>) -> HashSet<String> {
    let mut taken = HashSet::new();
    for n in notes {
        if let Some(id) = n
            .frontmatter
            .as_ref()
            .and_then(|f| f.fields.get("id"))
            .and_then(|v| v.as_str())
        {
            taken.insert(id.to_owned());
        }
        for t in &n.tasks {
            for k in &t.tokens {
                if k.key == KnownKey::Id.as_str() || k.key == KnownKey::Prev.as_str() {
                    taken.extend(k.value.clone());
                } else if k.key == KnownKey::BlockedBy.as_str() {
                    taken.extend(k.value.as_deref().map(|v| v.trim().to_owned()));
                }
            }
        }
        taken.extend(
            n.links
                .iter()
                .filter(|l| l.kind == LinkKind::Task)
                .map(|l| l.target.clone()),
        );
    }
    taken
}

/// Ids written more than once across `notes` (R-3.1.30), ordered by id.
#[must_use]
pub fn find_duplicate_ids<'a>(notes: impl IntoIterator<Item = &'a ParsedNote>) -> Vec<DuplicateId> {
    let mut by_id: BTreeMap<String, Vec<IdOccurrence>> = BTreeMap::new();
    for (id, occ) in occurrences(&ordered(notes)) {
        by_id.entry(id).or_default().push(occ);
    }
    by_id
        .into_iter()
        .filter(|(_, o)| o.len() > 1)
        .map(|(id, occurrences)| DuplicateId { id, occurrences })
        .collect()
}

/// Plans the repair of duplicate ids (R-3.1.30): the first occurrence in path order keeps its
/// id, every later one gets a new id from `id_gen`, unused anywhere in the notes (ids, `@prev`
/// values and `[[@...]]` targets included). Only the `@id(...)` token or the frontmatter `id`
/// line changes. Returns one [`IdRepair`] per note that changes, in path order. Applying them
/// and planning again yields nothing.
///
/// A note id written in a form without its own `id:` line (a flow mapping) is left alone.
///
/// # Errors
/// [`IdError::Exhausted`] if no unused id could be generated.
pub fn plan_id_repairs<'a>(
    notes: impl IntoIterator<Item = &'a ParsedNote>,
    id_gen: &mut dyn IdGen,
) -> Result<Vec<IdRepair>, IdError> {
    let notes = ordered(notes);
    let all = occurrences(&notes);
    let mut taken = taken_ids(notes.iter().copied());
    let mut seen: HashSet<&str> = HashSet::new();
    let mut repairs: BTreeMap<VaultPath, IdRepair> = BTreeMap::new();
    for (id, occ) in &all {
        if seen.insert(id.as_str()) {
            continue;
        }
        let is_taken = |s: &str| taken.contains(s);
        let (new, edit) = match occ.owner {
            IdOwner::Task { .. } => {
                let new = TaskId::generate(id_gen, &is_taken)?.as_str().to_owned();
                let edit = Edit::replace(occ.span, format!("@id({new})"));
                (new, edit)
            }
            IdOwner::Note => {
                let new = NoteId::generate(id_gen, &is_taken)?.as_str().to_owned();
                let Some(note) = notes.iter().find(|n| n.path == occ.path) else {
                    continue;
                };
                let Ok(edit) = note.set_frontmatter_field("id", &new) else {
                    continue;
                };
                (new, edit)
            }
        };
        taken.insert(new.clone());
        let repair = repairs.entry(occ.path.clone()).or_insert_with(|| IdRepair {
            path: occ.path.clone(),
            edits: Vec::new(),
            changes: Vec::new(),
        });
        repair.edits.push(edit);
        repair.changes.push(IdChange {
            owner: occ.owner,
            old: id.clone(),
            new,
        });
    }
    Ok(repairs.into_values().collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::ids::SeededIdGen;

    fn note(path: &str, text: &str) -> ParsedNote {
        ParsedNote::parse(VaultPath::new(path).unwrap(), text)
    }

    #[test]
    fn r_3_1_30_finds_duplicates_in_path_order() {
        // R-3.1.30
        let notes = [
            note("b.md", "- [ ] B @id(t-aaaa)\n"),
            note(
                "a.md",
                "---\nid: n-1111\n---\n- [ ] A @id(t-aaaa)\n- [ ] A2 @id(t-bbbb) @id(t-aaaa)\n",
            ),
            note("c.md", "---\nid: n-1111\n---\n- [ ] C @id(bad)\n"),
        ];
        let d = find_duplicate_ids(&notes);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].id, "n-1111");
        assert_eq!(d[0].occurrences[0].path.as_str(), "a.md");
        assert_eq!(d[0].occurrences[0].owner, IdOwner::Note);
        assert_eq!(d[1].id, "t-aaaa");
        let paths: Vec<_> = d[1]
            .occurrences
            .iter()
            .map(|o| (o.path.as_str(), o.owner))
            .collect();
        assert_eq!(
            paths,
            [
                ("a.md", IdOwner::Task { index: 0 }),
                ("b.md", IdOwner::Task { index: 0 })
            ]
        );
    }

    #[test]
    fn r_3_1_30_repairs_later_occurrences_only() {
        // R-3.1.30
        let notes = [
            note("b.md", "x\n- [ ] B @id(t-aaaa) @p(high)\n"),
            note(
                "a.md",
                "---\nid: n-1111\ntitle: A\n---\n- [ ] A @id(t-aaaa)\n- [ ] A3 @id(t-aaaa)\n",
            ),
            note("c.md", "---\r\nid: n-1111\r\n---\r\n"),
            note("d.md", "---\n{id: n-1111}\n---\n"),
        ];
        let mut g = SeededIdGen::new(1);
        let repairs = plan_id_repairs(&notes, &mut g).unwrap();
        let paths: Vec<_> = repairs.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["a.md", "b.md", "c.md"]);
        let a = &repairs[0];
        assert_eq!(a.changes.len(), 1);
        assert_eq!(a.changes[0].owner, IdOwner::Task { index: 1 });
        let a_text = notes[1].apply(&a.edits).unwrap();
        assert!(
            a_text.starts_with(
                "---\nid: n-1111\ntitle: A\n---\n- [ ] A @id(t-aaaa)\n- [ ] A3 @id(t-"
            )
        );
        let b_text = notes[0].apply(&repairs[1].edits).unwrap();
        assert!(b_text.starts_with("x\n- [ ] B @id(t-") && b_text.ends_with(") @p(high)\n"));
        assert_ne!(b_text, notes[0].source());
        let c_text = notes[2].apply(&repairs[2].edits).unwrap();
        assert!(
            c_text.starts_with("---\r\nid: n-") && c_text.ends_with("\r\n---\r\n"),
            "{c_text:?}"
        );
        // The new ids are all different from each other and from the old one.
        let new: HashSet<_> = repairs
            .iter()
            .flat_map(|r| r.changes.iter().map(|c| c.new.clone()))
            .collect();
        assert_eq!(new.len(), 3);
        assert!(!new.contains("t-aaaa"));
    }

    #[test]
    fn r_3_1_30_new_ids_avoid_prev_and_link_targets() {
        // R-3.1.30
        struct Fixed(Vec<u64>);
        impl IdGen for Fixed {
            fn next_u64(&mut self) -> u64 {
                self.0.remove(0)
            }
        }
        // Bits 0 encode as "000000", bits 1 as "100000".
        let notes = [note(
            "a.md",
            "- [ ] A @id(t-aaaa)\n- [ ] B @id(t-aaaa) @prev(t-000000)\n[[@t-100000]]\n",
        )];
        let mut g = Fixed(vec![0, 1, 2]);
        let r = plan_id_repairs(&notes, &mut g).unwrap();
        assert_eq!(r[0].changes[0].new, "t-200000");
        // A task's second `@id` is written in the vault too, so repair avoids it (R-3.1.29),
        // as id generation for new tasks does.
        let notes = [note(
            "a.md",
            "- [ ] A @id(t-aaaa)\n- [ ] B @id(t-aaaa)\n- [ ] C @id(t-bbbb) @id(t-000000)\n",
        )];
        let mut g = Fixed(vec![0, 1]);
        let r = plan_id_repairs(&notes, &mut g).unwrap();
        assert_eq!(r[0].changes[0].new, "t-100000");
        // A missing blocker's id is avoided too, so no new id turns some task into its blocker
        // (R-3.1.70, R-3.1.42).
        let notes = [note(
            "a.md",
            "- [ ] A @id(t-aaaa)\n- [ ] B @id(t-aaaa) @blocked-by( t-000000 )\n",
        )];
        let mut g = Fixed(vec![0, 1]);
        let r = plan_id_repairs(&notes, &mut g).unwrap();
        assert_eq!(r[0].changes[0].new, "t-100000");
    }

    #[test]
    fn r_3_1_30_gives_up_when_every_id_is_taken() {
        // R-3.1.30
        struct Zero;
        impl IdGen for Zero {
            fn next_u64(&mut self) -> u64 {
                0
            }
        }
        let text = "- [ ] A @id(t-aaaa)\n- [ ] B @id(t-aaaa)\n- [ ] C @id(t-000000)\n- [ ] D @id(t-0000000)\n- [ ] E @id(t-00000000)\n";
        let notes = [note("a.md", text)];
        assert_eq!(plan_id_repairs(&notes, &mut Zero), Err(IdError::Exhausted));
        let n = [
            note("a.md", "---\nid: n-aaaa\n---\n"),
            note("b.md", "---\nid: n-aaaa\n---\n"),
            note("c.md", "---\nid: n-000000\n---\n"),
            note(
                "d.md",
                "- [ ] @id(t-zzzz)\n[[@n-0000000]] [[@n-00000000]]\n",
            ),
        ];
        assert_eq!(plan_id_repairs(&n, &mut Zero), Err(IdError::Exhausted));
        let json = serde_json::to_value(IdOwner::Task { index: 2 }).unwrap();
        assert_eq!(json, serde_json::json!({"kind": "task", "index": 2}));
    }
}
