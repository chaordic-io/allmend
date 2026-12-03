// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one link resolver (R-3.1.49, R-3.2.22): which note a wiki target or a markdown destination
//! names. Operations and lint ([`super::NoteSet`]) and the index, its backlinks and the UI
//! ([`crate::index::Index`]) all resolve through [`resolve_wiki`] and [`resolve_markdown`], over
//! their own lookup tables, so a link the app shows as broken is the one lint reports, and the
//! one a rename leaves alone (docs/decisions/2026-11-27-one-link-resolver-matching-paths-ignoring-case.md).

use std::collections::{BTreeMap, BTreeSet};

use unicode_normalization::UnicodeNormalization;

use super::links::resolve_relative;
use crate::model::fold::fold;
use crate::model::{Link, LinkKind, LinkSyntax};
use crate::paths::VaultPath;

/// A lookup table of the notes a link can resolve to, each keyed by [`fold`] (NFC, then lower
/// case).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Table {
    /// The note's path.
    Path,
    /// The note's file name and its stem (the name without `.md`).
    Name,
    /// The note's title (R-3.1.7).
    Title,
}

/// The notes a link resolves against.
pub(crate) trait LinkTables {
    /// Among the notes whose folded key in `table` is `key`, the first in path order for which
    /// `prefer` holds, else the first in path order; `None` if there are none.
    fn first(
        &self,
        table: Table,
        key: &str,
        prefer: &dyn Fn(&VaultPath) -> bool,
    ) -> Option<VaultPath>;
}

/// The keys a note is filed under in `table`, folded.
pub(crate) fn keys(path: &VaultPath, title: &str, table: Table) -> Vec<String> {
    match table {
        Table::Path => vec![fold(path.as_str())],
        Table::Name => {
            let name = fold(path.file_name());
            let stem = fold(path.file_stem());
            if name == stem {
                vec![name]
            } else {
                vec![name, stem]
            }
        }
        Table::Title => vec![fold(title)],
    }
}

/// A note found by path: `path` itself or `path.md`, letter case ignored (NFC-folded). Paths
/// that differ only in case are a lint error (R-3.1.3); among them the one spelt exactly as
/// written wins, else the first in path order.
fn by_path(t: &impl LinkTables, path: &str) -> Option<VaultPath> {
    let exact: String = path.nfc().collect();
    let exact_md = format!("{exact}.md");
    let prefer = |p: &VaultPath| p.as_str() == exact || p.as_str() == exact_md;
    let folded = fold(path);
    t.first(Table::Path, &folded, &prefer)
        .or_else(|| t.first(Table::Path, &format!("{folded}.md"), &prefer))
}

/// The note a wiki target names (R-3.1.49, R-3.2.22): by path (with or without `.md`), then,
/// for a target without `/`, by file name (with or without `.md`), then by title. Paths, names
/// and titles all compare NFC-folded, ignoring letter case; within each step the first note in
/// path order wins (a path spelt exactly as written first). The target is trimmed; an empty one
/// names nothing (the caller resolves `[[#heading]]` to its own note).
pub(crate) fn resolve_wiki(t: &impl LinkTables, target: &str) -> Option<VaultPath> {
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    by_path(t, target)
        .or_else(|| {
            (!target.contains('/'))
                .then(|| t.first(Table::Name, &fold(target), &|_| false))
                .flatten()
        })
        .or_else(|| t.first(Table::Title, &fold(target), &|_| false))
}

/// The note a markdown destination in the note at `from` names (R-3.1.49, R-3.2.22): relative to
/// `from`'s folder (a leading `/` is the vault root), by path only, with or without `.md`,
/// letter case ignored as for wiki paths.
pub(crate) fn resolve_markdown(
    t: &impl LinkTables,
    from: &VaultPath,
    dest: &str,
) -> Option<VaultPath> {
    let path = resolve_relative(from.parent().as_ref(), dest)?;
    by_path(t, &path)
}

/// The vault's files that are not notes (attachments, R-3.1.59), as a link resolves to them:
/// by folded path, and by folded file name (with its extension; a file has no title and is not
/// found by its stem, so `[[receipt]]` never names `receipt.pdf`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileTable {
    by_path: BTreeMap<String, BTreeSet<VaultPath>>,
    by_name: BTreeMap<String, BTreeSet<VaultPath>>,
}

impl FileTable {
    /// A table of `paths`; those that are not attachments (notes, files under `.allmend/`,
    /// [`crate::paths::is_attachment`]) are left out.
    pub fn new<'a>(paths: impl IntoIterator<Item = &'a VaultPath>) -> Self {
        let mut t = Self::default();
        for p in paths {
            t.insert(p.clone());
        }
        t
    }

    /// Adds a file (a note or a file under `.allmend/` is ignored).
    pub fn insert(&mut self, path: VaultPath) {
        if !crate::paths::is_attachment(&path) {
            return;
        }
        self.by_name
            .entry(fold(path.file_name()))
            .or_default()
            .insert(path.clone());
        self.by_path
            .entry(fold(path.as_str()))
            .or_default()
            .insert(path);
    }

    /// Removes a file.
    pub fn remove(&mut self, path: &VaultPath) {
        for (map, key) in [
            (&mut self.by_path, fold(path.as_str())),
            (&mut self.by_name, fold(path.file_name())),
        ] {
            if let Some(set) = map.get_mut(&key) {
                set.remove(path);
                if set.is_empty() {
                    map.remove(&key);
                }
            }
        }
    }

    /// Whether the table has no file.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    /// Whether the table has `path`.
    #[must_use]
    pub fn contains(&self, path: &VaultPath) -> bool {
        self.by_path
            .get(&fold(path.as_str()))
            .is_some_and(|s| s.contains(path))
    }

    /// Every file, in path order.
    pub fn paths(&self) -> impl Iterator<Item = &VaultPath> {
        let mut all: Vec<&VaultPath> = self.by_path.values().flatten().collect();
        all.sort();
        all.into_iter()
    }

    /// The file a link written in the note `from` names (R-3.1.49 for files, R-3.1.59): a wiki
    /// target by path, then (without `/`) by file name; a markdown destination relative to
    /// `from`'s folder, by path. Task, external and empty-target links name no file.
    #[must_use]
    pub fn resolve(&self, from: &VaultPath, link: &Link) -> Option<VaultPath> {
        self.resolve_parts(from, link.kind, link.syntax, &link.target)
    }

    /// [`FileTable::resolve`] for a link given by its parts.
    #[must_use]
    pub fn resolve_parts(
        &self,
        from: &VaultPath,
        kind: LinkKind,
        syntax: LinkSyntax,
        target: &str,
    ) -> Option<VaultPath> {
        if matches!(kind, LinkKind::Task | LinkKind::External) || target.trim().is_empty() {
            return None;
        }
        match syntax {
            LinkSyntax::Wiki => resolve_wiki(self, target),
            LinkSyntax::Markdown => resolve_markdown(self, from, target),
        }
    }
}

impl LinkTables for FileTable {
    fn first(
        &self,
        table: Table,
        key: &str,
        prefer: &dyn Fn(&VaultPath) -> bool,
    ) -> Option<VaultPath> {
        let set = match table {
            Table::Path => self.by_path.get(key),
            Table::Name => self.by_name.get(key),
            Table::Title => None,
        }?;
        set.iter()
            .find(|p| prefer(p))
            .or_else(|| set.first())
            .cloned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::collections::BTreeMap;

    use proptest::prelude::*;

    use super::*;

    /// Tables over (path, title) pairs, for testing the rules on their own.
    struct Notes(Vec<(VaultPath, String)>);

    impl LinkTables for Notes {
        fn first(
            &self,
            table: Table,
            key: &str,
            prefer: &dyn Fn(&VaultPath) -> bool,
        ) -> Option<VaultPath> {
            let mut all: Vec<&VaultPath> = self
                .0
                .iter()
                .filter(|(p, t)| keys(p, t, table).iter().any(|k| k == key))
                .map(|(p, _)| p)
                .collect();
            all.sort();
            all.iter()
                .find(|p| prefer(p))
                .or_else(|| all.first())
                .map(|p| (*p).clone())
        }
    }

    fn notes(list: &[(&str, &str)]) -> Notes {
        Notes(
            list.iter()
                .map(|(p, t)| (VaultPath::new(p).unwrap(), (*t).to_owned()))
                .collect(),
        )
    }

    fn wiki(n: &Notes, target: &str) -> Option<String> {
        resolve_wiki(n, target).map(|p| p.as_str().to_owned())
    }

    #[test]
    fn r_3_1_49_paths_names_and_titles_ignore_case() {
        // R-3.1.49, R-3.2.22 (docs/decisions/2026-11-27-one-link-resolver-matching-paths-ignoring-case.md)
        let n = notes(&[
            ("notes/Plan.md", "Quarterly plan"),
            ("b/plan.md", "Other"),
            ("Café.md", "Café"),
        ]);
        assert_eq!(wiki(&n, "Notes/plan").as_deref(), Some("notes/Plan.md"));
        assert_eq!(wiki(&n, "NOTES/PLAN.MD").as_deref(), Some("notes/Plan.md"));
        // By name: the first in path order.
        assert_eq!(wiki(&n, "PLAN").as_deref(), Some("b/plan.md"));
        assert_eq!(wiki(&n, "plan.md").as_deref(), Some("b/plan.md"));
        // A target with `/` is a path only.
        assert_eq!(wiki(&n, "x/plan"), None);
        assert_eq!(wiki(&n, "quarterly PLAN").as_deref(), Some("notes/Plan.md"));
        // NFD and NFC fold alike.
        assert_eq!(wiki(&n, "cafe\u{301}").as_deref(), Some("Café.md"));
        assert_eq!(wiki(&n, "  "), None);
        assert_eq!(wiki(&n, " notes/plan ").as_deref(), Some("notes/Plan.md"));
        let from = VaultPath::new("b/x.md").unwrap();
        let md = |d: &str| resolve_markdown(&n, &from, d).map(|p| p.as_str().to_owned());
        assert_eq!(md("../Notes/plan.md").as_deref(), Some("notes/Plan.md"));
        assert_eq!(md("PLAN").as_deref(), Some("b/plan.md"));
        assert_eq!(md("/café.md").as_deref(), Some("Café.md"));
        assert_eq!(md("../../x.md"), None);
    }

    #[test]
    fn r_3_1_3_case_twins_prefer_the_exact_spelling() {
        // R-3.1.3: twins are a lint error; until fixed, a path spelt exactly wins.
        let n = notes(&[("Plan.md", "A"), ("plan.md", "B")]);
        assert_eq!(wiki(&n, "plan").as_deref(), Some("plan.md"));
        assert_eq!(wiki(&n, "Plan").as_deref(), Some("Plan.md"));
        assert_eq!(wiki(&n, "PLAN").as_deref(), Some("Plan.md"));
    }

    #[test]
    fn r_3_1_59_a_file_table_holds_only_attachments() {
        // R-3.1.59: notes and the vault's own files under `.allmend/` are never link targets as
        // files.
        let p = |s: &str| VaultPath::new(s).unwrap();
        let mut t = FileTable::new(&[p("a/scan.png"), p("Plan.md"), p(".allmend/config.toml")]);
        t.insert(p(".Allmend/state.json"));
        let all: Vec<&str> = t.paths().map(VaultPath::as_str).collect();
        assert_eq!(all, ["a/scan.png"]);
        assert_eq!(
            t.resolve_parts(
                &p("x.md"),
                LinkKind::Note,
                LinkSyntax::Wiki,
                ".allmend/config.toml"
            ),
            None
        );
    }

    proptest! {
        /// Any spelling of a note's path that folds alike resolves to that note.
        #[test]
        fn a_path_in_any_case_resolves(
            names in proptest::collection::btree_set("[a-zA-Zé]{1,6}", 1..6),
            flips in proptest::collection::vec(any::<bool>(), 6),
            pick in any::<proptest::sample::Index>(),
        ) {
            let mut by_fold = BTreeMap::new();
            for name in &names {
                by_fold.entry(fold(name)).or_insert_with(|| name.clone());
            }
            let list: Vec<(String, String)> =
                by_fold.values().map(|s| (format!("d/x{s}.md"), String::new())).collect();
            let refs: Vec<(&str, &str)> =
                list.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
            let n = notes(&refs);
            let (path, _) = &list[pick.index(list.len())];
            let spelt: String = path
                .chars()
                .zip(flips.iter().cycle())
                .map(|(c, &f)| if f { c.to_uppercase().next().unwrap_or(c) } else { c })
                .collect();
            prop_assert_eq!(wiki(&n, &spelt), Some(path.clone()));
        }
    }
}
