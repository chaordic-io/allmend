// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which project a task belongs to (R-3.1.36 to R-3.1.40).
//!
//! [`Projects::resolve`] finds the projects among a vault's notes: every folder whose `index.md`
//! has `type: project`, wherever it is, and their nesting (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
//! [`Projects::project_of`] answers which project a task belongs to: its own
//! `@project(key)`, else its parent task's project, else its location, else none.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::format::ParsedNote;
use crate::model::Note;
use crate::paths::VaultPath;

/// A project key: the value of `key:` and of `@project(...)`. Serialised as a string.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectKey(String);

/// Why a string is not a project key.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a project key: it must be non-empty, without spaces, parentheses, backticks or `]]`"
)]
pub struct KeyError(pub String);

impl ProjectKey {
    /// Validates a key (R-3.1.37): non-empty, no whitespace, no `(`, `)`, `` ` `` or `]]`.
    ///
    /// # Errors
    /// [`KeyError`] if the key could not be written as `@project(key)` and read back.
    pub fn new(key: &str) -> Result<Self, KeyError> {
        let ok = !key.is_empty()
            && !key
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '(' | ')' | '`'))
            && !key.contains("]]");
        if ok {
            Ok(Self(key.to_owned()))
        } else {
            Err(KeyError(key.to_owned()))
        }
    }

    /// The key as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProjectKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for ProjectKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ProjectKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        ProjectKey::new(&s).map_err(serde::de::Error::custom)
    }
}

/// The key generated from a title when a project has none (R-3.1.38): lowercase; every run of
/// characters other than letters and digits becomes one `-`; leading and trailing `-` dropped;
/// `project` if nothing is left. `Website relaunch` → `website-relaunch`.
#[must_use]
pub fn key_from_title(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "project".to_owned()
    } else {
        out.to_owned()
    }
}

/// A project: a folder (R-3.1.36).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// Its key.
    pub key: ProjectKey,
    /// Whether the key was generated from the folder's name because its `index.md` has no
    /// valid, unique `key:` (it is not in the file until written, see
    /// `ops::ensure_project_key`).
    pub key_generated: bool,
    /// Its note: `<folder>/index.md` (any letter case), which marks the folder (R-3.1.36).
    pub note: VaultPath,
    /// Whether `note` exists: always, now that the note is what makes the folder a project
    /// (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md);
    /// kept for the clients that read it.
    pub has_index: bool,
    /// The project's folder.
    pub folder: VaultPath,
    /// The enclosing project, for a sub-project.
    pub parent: Option<ProjectKey>,
    /// Its title: `title:` in its `index.md`, else the folder's name.
    pub title: String,
    /// `status:` from its `index.md`.
    pub status: Option<String>,
}

impl Project {
    /// Its status (R-3.1.67), with any value it does not know read as active.
    #[must_use]
    pub fn project_status(&self) -> ProjectStatus {
        ProjectStatus::read(self.status.as_deref()).unwrap_or(ProjectStatus::Active)
    }

    /// Whether its own status is `done` or `archived` (R-3.1.67).
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.project_status().is_closed()
    }
}

/// A project's `status:` (R-3.1.67).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    /// `active`, and a missing or empty `status:`.
    Active,
    /// `paused`: counts as active.
    Paused,
    /// `done`: out of the lists.
    Done,
    /// `archived`: out of the lists.
    Archived,
}

impl ProjectStatus {
    /// Every status, in the order the filter names them.
    pub const ALL: [ProjectStatus; 4] = [Self::Active, Self::Paused, Self::Done, Self::Archived];

    /// The value as written (`archived`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Archived => "archived",
        }
    }

    /// Whether it leaves the lists: `done` or `archived` (R-3.1.67, R-3.2.31).
    #[must_use]
    pub const fn is_closed(self) -> bool {
        matches!(self, Self::Done | Self::Archived)
    }

    /// A `status:` value as written: one of the four ignoring ASCII case and surrounding space;
    /// missing or empty is active; `None` for any other value (lint's `invalid-project-status`).
    #[must_use]
    pub fn read(value: Option<&str>) -> Option<Self> {
        let v = value.map_or("", str::trim);
        if v.is_empty() {
            return Some(Self::Active);
        }
        Self::ALL
            .into_iter()
            .find(|s| s.as_str().eq_ignore_ascii_case(v))
    }
}

impl std::str::FromStr for ProjectStatus {
    type Err = ();
    /// Exactly one of the four names, in lower case.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL.into_iter().find(|p| p.as_str() == s).ok_or(())
    }
}

/// A problem found while resolving projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ProjectIssue {
    /// Two project notes declare the same key; the first in path order keeps it.
    DuplicateKey {
        /// The key.
        key: String,
        /// The note that keeps it.
        kept: VaultPath,
        /// The note that lost it (it gets a generated key).
        duplicate: VaultPath,
    },
    /// A project note's `key:` cannot be used as a key.
    InvalidKey {
        /// The note.
        note: VaultPath,
        /// The value.
        key: String,
    },
}

/// Where a task's project comes from (R-3.1.39).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectSource {
    /// Its own `@project(key)`.
    Token,
    /// Its parent task's project.
    Parent,
    /// The note it is in.
    Location,
}

/// A task's project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    /// The key. From a token it may name no project (`resolved` is false).
    pub key: String,
    /// Where it comes from.
    pub source: ProjectSource,
    /// Whether a project with this key exists.
    pub resolved: bool,
}

/// The projects of one vault.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Projects {
    /// Every project, in path order of its note.
    pub list: Vec<Project>,
    #[serde(skip)]
    by_key: BTreeMap<String, usize>,
}

/// Whether `path` is a folder's index note: `index.md`, ignoring letter case (R-3.1.3).
pub(crate) fn is_index(path: &VaultPath) -> bool {
    path.file_name().eq_ignore_ascii_case("index.md")
}

/// Whether `folder` is `path`'s folder or one above it.
pub(crate) fn is_inside(path: &VaultPath, folder: &VaultPath) -> bool {
    path.as_str()
        .strip_prefix(folder.as_str())
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The folder `path` is directly in.
fn folder_of(path: &VaultPath) -> Option<VaultPath> {
    path.parent()
}

/// A project folder found by [`Projects::resolve`]: the folder, its `index.md` path, and that
/// note when it exists.
type Candidate<'a> = (VaultPath, VaultPath, Option<&'a Note>);

/// The keys of the candidates (R-3.1.37, R-3.1.38): explicit valid keys first, in path order,
/// then keys generated from the folder names; with the problems found.
/// Each candidate's key and whether it was generated.
type Keys = Vec<Option<(ProjectKey, bool)>>;

fn assign_keys(candidates: &[Candidate<'_>]) -> (Keys, Vec<ProjectIssue>) {
    let mut issues = Vec::new();
    let mut keys: Keys = vec![None; candidates.len()];
    let mut taken: BTreeMap<String, VaultPath> = BTreeMap::new();
    for (i, (_, note, index)) in candidates.iter().enumerate() {
        let Some(k) = index.and_then(|n| n.key.as_ref()) else {
            continue;
        };
        match ProjectKey::new(k) {
            Err(_) => issues.push(ProjectIssue::InvalidKey {
                note: note.clone(),
                key: k.clone(),
            }),
            Ok(key) => {
                if let Some(kept) = taken.get(key.as_str()) {
                    issues.push(ProjectIssue::DuplicateKey {
                        key: k.clone(),
                        kept: kept.clone(),
                        duplicate: note.clone(),
                    });
                } else {
                    taken.insert(key.as_str().to_owned(), note.clone());
                    keys[i] = Some((key, false));
                }
            }
        }
    }
    for (i, (folder, note, _)) in candidates.iter().enumerate() {
        if keys[i].is_some() {
            continue;
        }
        let base = key_from_title(folder.file_name());
        let mut candidate = base.clone();
        let mut k = 2;
        while taken.contains_key(&candidate) {
            candidate = format!("{base}-{k}");
            k += 1;
        }
        taken.insert(candidate.clone(), note.clone());
        keys[i] = ProjectKey::new(&candidate).ok().map(|key| (key, true));
    }
    (keys, issues)
}

/// Whether `name` names a project with this title, folder name and key, as
/// [`Projects::by_name`] matches them (R-3.7.15): any of them, ignoring case and accents. A
/// project not written yet passes what it is planned to have.
#[must_use]
pub fn is_named(name: &str, title: &str, folder: Option<&str>, key: Option<&str>) -> bool {
    use crate::model::fold::eq_loose;
    let name = name.trim();
    eq_loose(title, name)
        || folder.is_some_and(|f| eq_loose(f, name))
        || key.is_some_and(|k| eq_loose(k, name))
}

impl Projects {
    /// Finds the projects among `notes` (R-3.1.36 to R-3.1.38): every folder whose `index.md`
    /// has `type: project`, wherever it is (the vault's root is never one). Returns them with
    /// the problems found. Explicit valid keys (`key:` in `index.md`) are taken first, in path
    /// order; then projects without one get a key from their folder's name, made unique with
    /// `-2`, `-3`, … .
    #[must_use]
    pub fn resolve(notes: &[Note]) -> (Projects, Vec<ProjectIssue>) {
        // Each folder's index note, its name compared ignoring letter case (R-3.1.3), so
        // `Index.md` is the index and no second `index.md` is ever created next to it. The
        // first in path order is the folder's index; only it can mark the folder.
        let mut index_of: BTreeMap<String, &Note> = BTreeMap::new();
        for n in notes {
            if is_index(&n.path)
                && let Some(folder) = folder_of(&n.path)
            {
                index_of.entry(folder.case_key()).or_insert(n);
            }
        }
        let mut folders: BTreeSet<VaultPath> = BTreeSet::new();
        for n in index_of.values() {
            if n.is_project()
                && let Some(folder) = folder_of(&n.path)
            {
                folders.insert(folder);
            }
        }
        let candidates: Vec<Candidate<'_>> = folders
            .into_iter()
            .filter_map(|folder| {
                let index = index_of.get(&folder.case_key()).copied();
                let note = match index {
                    Some(n) => n.path.clone(),
                    None => VaultPath::new(&format!("{folder}/index.md")).ok()?,
                };
                Some((folder, note, index))
            })
            .collect();
        let (keys, issues) = assign_keys(&candidates);
        let mut list: Vec<Project> = candidates
            .into_iter()
            .zip(keys)
            .filter_map(|((folder, note, index), key)| {
                let (key, key_generated) = key?;
                Some(Project {
                    key,
                    key_generated,
                    has_index: index.is_some(),
                    title: index
                        .and_then(|n| n.title_field.clone())
                        .unwrap_or_else(|| folder.file_name().to_owned()),
                    status: index.and_then(|n| n.status.clone()),
                    note,
                    folder,
                    parent: None,
                })
            })
            .collect();
        let folders: Vec<(VaultPath, ProjectKey)> = list
            .iter()
            .map(|p| (p.folder.clone(), p.key.clone()))
            .collect();
        for p in &mut list {
            p.parent = folders
                .iter()
                .filter(|(f, _)| f != &p.folder && is_inside(&p.folder, f))
                .max_by_key(|(f, _)| f.as_str().len())
                .map(|(_, k)| k.clone());
        }
        let by_key = list
            .iter()
            .enumerate()
            .map(|(i, p)| (p.key.as_str().to_owned(), i))
            .collect();
        (Projects { list, by_key }, issues)
    }

    /// Whether `note` would be a project under the old rules but is not one now (R-3.1.36,
    /// lint `single-note-project`): a note with `type: project` that is not an `index.md` in a
    /// folder.
    #[must_use]
    pub fn is_single_note_project(note: &Note) -> bool {
        note.is_project() && !(is_index(&note.path) && folder_of(&note.path).is_some())
    }

    /// The project whose title, folder name or key matches `name`, ignoring case and accents
    /// (R-3.7.15): the first in path order.
    #[must_use]
    pub fn by_name(&self, name: &str) -> Option<&Project> {
        self.list.iter().find(|p| {
            is_named(
                name,
                &p.title,
                Some(p.folder.file_name()),
                Some(p.key.as_str()),
            )
        })
    }

    /// The project with `key`.
    #[must_use]
    pub fn by_key(&self, key: &str) -> Option<&Project> {
        self.by_key.get(key).map(|&i| &self.list[i])
    }

    /// A key for a new project titled `title` that no project has: the title's key, then
    /// `-2`, `-3`, … as [`Projects::resolve`] numbers generated keys.
    #[must_use]
    pub fn free_key(&self, title: &str) -> String {
        let base = key_from_title(title);
        let mut candidate = base.clone();
        let mut k = 2;
        while self.by_key(&candidate).is_some() {
            candidate = format!("{base}-{k}");
            k += 1;
        }
        candidate
    }

    /// The project whose note is `note`.
    #[must_use]
    pub fn by_note(&self, note: &VaultPath) -> Option<&Project> {
        self.list.iter().find(|p| &p.note == note)
    }

    /// The project a note belongs to by location (R-3.1.39): the nearest project folder that
    /// contains it.
    #[must_use]
    pub fn project_at(&self, path: &VaultPath) -> Option<&Project> {
        self.list
            .iter()
            .filter(|p| is_inside(path, &p.folder))
            .max_by_key(|p| p.folder.as_str().len())
    }

    /// The direct sub-projects of `key`, in path order.
    #[must_use]
    pub fn children(&self, key: &str) -> Vec<&Project> {
        self.list
            .iter()
            .filter(|p| p.parent.as_ref().is_some_and(|k| k.as_str() == key))
            .collect()
    }

    /// `key` and every project nested under it, for roll-up views.
    #[must_use]
    pub fn descendants(&self, key: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut todo = vec![key.to_owned()];
        while let Some(k) = todo.pop() {
            if out.insert(k.clone()) {
                todo.extend(
                    self.children(&k)
                        .into_iter()
                        .map(|p| p.key.as_str().to_owned()),
                );
            }
        }
        out
    }

    /// The project of task `task` in `note` (R-3.1.39, R-3.1.40): its own `@project(key)` (the
    /// first one with a non-empty value), else its parent task's project, else its location's,
    /// else none. Links never count.
    #[must_use]
    pub fn project_of(&self, note: &ParsedNote, task: usize) -> Option<Membership> {
        self.membership(&note.path, task, |i| {
            let t = note.tasks.get(i)?;
            Some((t.project(), t.parent))
        })
    }

    /// The one walk behind every "which project is this task in" answer (R-3.1.39, R-3.1.40),
    /// shared by [`Projects::project_of`] and the index. `step(i)` gives task `i`'s own
    /// `@project` key (the first non-empty one, trimmed) and its parent task, or `None` when
    /// there is no task `i`.
    pub fn membership<'a>(
        &self,
        path: &VaultPath,
        task: usize,
        step: impl Fn(usize) -> Option<(Option<&'a str>, Option<usize>)>,
    ) -> Option<Membership> {
        match Self::walk(task, step)? {
            Walked::Key(key, source) => Some(Membership {
                key: key.to_owned(),
                source,
                resolved: self.by_key(key).is_some(),
            }),
            Walked::Location => {
                let p = self.project_at(path)?;
                Some(Membership {
                    key: p.key.as_str().to_owned(),
                    source: ProjectSource::Location,
                    resolved: true,
                })
            }
        }
    }

    /// [`Projects::membership`]'s walk up the task's parents, allocating nothing and leaving the
    /// location's project to the caller: a `@project` key (its own or a parent's, trimmed), or
    /// the location. `None` when `step` finds no task. A list's query asks it for every task, and
    /// looks the location up once per note (R-3.2.28).
    pub(crate) fn walk<'a>(
        task: usize,
        step: impl Fn(usize) -> Option<(Option<&'a str>, Option<usize>)>,
    ) -> Option<Walked<'a>> {
        let mut source = None;
        let mut current = Some(task);
        while let Some(i) = current {
            let (key, parent) = step(i)?;
            if let Some(key) = key {
                return Some(Walked::Key(
                    key.trim(),
                    source.unwrap_or(ProjectSource::Token),
                ));
            }
            source = Some(ProjectSource::Parent);
            current = parent;
        }
        Some(Walked::Location)
    }
}

/// Where a task's project comes from ([`Projects::walk`]).
pub(crate) enum Walked<'a> {
    /// A `@project` key, trimmed, from the task itself or a parent task.
    Key(&'a str, ProjectSource),
    /// The task's location: the project whose folder holds its note.
    Location,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn parsed(path: &str, text: &str) -> ParsedNote {
        ParsedNote::parse(VaultPath::new(path).unwrap(), text)
    }

    #[test]
    fn r_3_7_15_is_named_by_title_folder_or_key_loosely() {
        let named = |n| is_named(n, "Café Plan", Some("cafe-plan"), Some("cp"));
        for name in [" cafe plan ", "CAFE-PLAN", "Cp"] {
            assert!(named(name), "{name}");
        }
        assert!(!named("plan"));
        // A project not planned yet is named only by its title.
        assert!(is_named("café plan", "Café Plan", None, None));
        assert!(!is_named("cp", "Café Plan", None, None));
    }

    fn project(path: &str, key: Option<&str>, title: &str) -> ParsedNote {
        let key = key.map_or_else(String::new, |k| format!("key: {k}\n"));
        parsed(
            path,
            &format!("---\ntype: project\n{key}status: active\n---\n# {title}\n"),
        )
    }

    fn resolve(notes: &[ParsedNote]) -> (Projects, Vec<ProjectIssue>) {
        let notes: Vec<Note> = notes.iter().map(ParsedNote::note).collect();
        Projects::resolve(&notes)
    }

    fn keys(p: &Projects) -> Vec<&str> {
        p.list.iter().map(|x| x.key.as_str()).collect()
    }

    #[test]
    fn r_3_1_36_projects_are_marked_folders_anywhere_with_nesting() {
        // R-3.1.36 (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md):
        // a folder is a project when its index.md has `type: project`, wherever it is; no folder
        // is special, so an unmarked folder in `projects/` is a plain folder (this test expected
        // every subfolder of `projects/` to be a project before that decision); a note with
        // `type: project` that is not a folder's index.md is not a project; folders inside a
        // project are plain unless their own index.md says `type: project`.
        let notes = [
            parsed("projects/Website/plan.md", "# Plan\n"),
            parsed("projects/Website/Design/mock.md", "# Mock\n"),
            parsed(
                "projects/Home move/index.md",
                "---\ntype: project\ntitle: Moving house\nstatus: active\n---\n# Whatever\n",
            ),
            project("acme/index.md", Some("acme"), "Acme"),
            project("acme/mobile/index.md", Some("mobile"), "Mobile app"),
            project("projects/Single.md", Some("single"), "Single"),
            project("index.md", Some("root"), "Root"),
            parsed("acme/meeting.md", "# Meeting\n"),
            parsed("notes/index.md", "# Not a project\n"),
            parsed("plain/index.md", "---\ntype: procedure\n---\n# Plain\n"),
        ];
        let (p, issues) = resolve(&notes);
        assert_eq!(issues, []);
        assert_eq!(keys(&p), ["acme", "mobile", "home-move"]);
        assert!(p.by_key("website").is_none());
        let home = p.by_key("home-move").unwrap();
        assert_eq!(home.title, "Moving house");
        assert_eq!(home.folder.as_str(), "projects/Home move");
        assert_eq!(home.note.as_str(), "projects/Home move/index.md");
        assert!(home.has_index);
        assert!(home.key_generated);
        assert_eq!(home.status.as_deref(), Some("active"));
        let acme = p.by_key("acme").unwrap();
        assert_eq!(acme.folder.as_str(), "acme");
        assert_eq!(acme.title, "acme");
        assert_eq!(acme.parent, None);
        assert_eq!(
            p.by_key("mobile")
                .unwrap()
                .parent
                .as_ref()
                .unwrap()
                .as_str(),
            "acme"
        );
        let at = |s: &str| {
            p.project_at(&VaultPath::new(s).unwrap())
                .map(|x| x.key.as_str().to_owned())
        };
        assert_eq!(at("acme/meeting.md").as_deref(), Some("acme"));
        assert_eq!(at("acme/mobile/notes/x.md").as_deref(), Some("mobile"));
        assert_eq!(at("projects/Website/Design/mock.md"), None);
        assert_eq!(at("projects/Single.md"), None);
        assert_eq!(at("index.md"), None);
        assert_eq!(at("acme.md"), None);
        assert_eq!(at("acmex/y.md"), None);
        assert_eq!(at("daily/2026-11-25.md"), None);
        let kids: Vec<_> = p.children("acme").iter().map(|x| x.key.as_str()).collect();
        assert_eq!(kids, ["mobile"]);
        assert_eq!(
            p.descendants("acme").into_iter().collect::<Vec<_>>(),
            ["acme", "mobile"]
        );
        assert!(p.by_key("nope").is_none());
        assert!(Projects::is_single_note_project(&notes[5].note()));
        assert!(Projects::is_single_note_project(&notes[6].note()));
        assert!(!Projects::is_single_note_project(&notes[3].note()));
        assert!(!Projects::is_single_note_project(&notes[0].note()));
        // `projects/` is a folder like any other: marked, it is a project, and the marked
        // folders inside it are its sub-projects.
        let mut with_root = notes.to_vec();
        with_root.push(project("projects/index.md", None, "All"));
        with_root.push(parsed("projects/Loose.md", "# Loose\n"));
        let (p, _) = resolve(&with_root);
        assert_eq!(keys(&p), ["acme", "mobile", "projects", "home-move"]);
        assert_eq!(
            p.by_key("home-move")
                .unwrap()
                .parent
                .as_ref()
                .unwrap()
                .as_str(),
            "projects"
        );
        assert_eq!(
            p.project_at(&VaultPath::new("projects/Loose.md").unwrap())
                .map(|x| x.key.as_str()),
            Some("projects")
        );
    }

    #[test]
    fn r_3_1_3_an_index_note_spelled_in_another_case_is_the_index() {
        // R-3.1.3: `Index.md` is the folder's index note; its fields count and it is the note
        // writes go to, so no clashing `index.md` is created next to it.
        let notes = [parsed(
            "projects/Site/Index.md",
            "---\ntype: project\nkey: site-x\ntitle: Site X\n---\n# Site\n",
        )];
        let (p, _) = resolve(&notes);
        let site = p.by_key("site-x").unwrap();
        assert_eq!(site.note.as_str(), "projects/Site/Index.md");
        assert_eq!(site.title, "Site X");
        assert!(site.has_index);
        assert!(!site.key_generated);
    }

    #[test]
    fn r_3_1_36_by_name_matches_title_folder_or_key_ignoring_case_and_accents() {
        // R-3.1.36, R-3.7.15
        let notes = [
            project("projects/Café/index.md", None, "Café"),
            parsed(
                "projects/web/index.md",
                "---\ntype: project\ntitle: Website relaunch\nkey: wr\n---\n",
            ),
        ];
        let (p, _) = resolve(&notes);
        let name = |n: &str| p.by_name(n).map(|x| x.key.as_str().to_owned());
        assert_eq!(name("cafe").as_deref(), Some("café"));
        assert_eq!(name("WEBSITE RELAUNCH").as_deref(), Some("wr"));
        assert_eq!(name("Web").as_deref(), Some("wr"));
        assert_eq!(name(" WR ").as_deref(), Some("wr"));
        assert_eq!(name("Websites"), None);
    }

    #[test]
    fn r_3_1_37_keys_are_unique_first_in_path_order_wins() {
        // R-3.1.37
        let notes = [
            project("projects/b/index.md", Some("web"), "B"),
            project("projects/a/index.md", Some("web"), "A"),
            project("projects/c/index.md", Some("bad key"), "Bad"),
        ];
        let (p, issues) = resolve(&notes);
        assert_eq!(
            p.by_key("web").unwrap().note.as_str(),
            "projects/a/index.md"
        );
        let b = p
            .by_note(&VaultPath::new("projects/b/index.md").unwrap())
            .unwrap();
        assert_eq!(b.key.as_str(), "b");
        assert!(b.key_generated);
        assert_eq!(
            p.by_note(&VaultPath::new("projects/c/index.md").unwrap())
                .unwrap()
                .key
                .as_str(),
            "c"
        );
        assert_eq!(issues.len(), 2);
        assert!(matches!(&issues[0], ProjectIssue::DuplicateKey { key, .. } if key == "web"));
        assert!(matches!(&issues[1], ProjectIssue::InvalidKey { key, .. } if key == "bad key"));
        for bad in ["", "a b", "a(b", "a)", "`a", "a]]"] {
            assert!(ProjectKey::new(bad).is_err(), "{bad}");
        }
        assert_ne!(KeyError("x".into()).to_string(), "");
        let k = ProjectKey::new("web").unwrap();
        assert_eq!(serde_json::to_string(&k).unwrap(), "\"web\"");
        assert_eq!(serde_json::from_str::<ProjectKey>("\"web\"").unwrap(), k);
        assert!(serde_json::from_str::<ProjectKey>("\"a b\"").is_err());
        assert_eq!(k.to_string(), "web");
    }

    #[test]
    fn r_3_1_38_generated_keys_come_from_folder_names() {
        // R-3.1.38 (keys from folder names, docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md)
        assert_eq!(key_from_title("Website relaunch"), "website-relaunch");
        assert_eq!(key_from_title("  Büro: Umzug 2027!! "), "büro-umzug-2027");
        assert_eq!(key_from_title("!!!"), "project");
        assert_eq!(key_from_title(""), "project");
        let notes = [
            project("projects/Website relaunch/index.md", None, "A"),
            project("projects/b/index.md", Some("website-relaunch"), "Other"),
            project("projects/website-relaunch/index.md", None, "C"),
            project("projects/!!!/index.md", None, "D"),
        ];
        let (p, _) = resolve(&notes);
        let keys: Vec<_> = p
            .list
            .iter()
            .map(|x| (x.folder.as_str(), x.key.as_str(), x.key_generated))
            .collect();
        assert_eq!(
            keys,
            [
                ("projects/!!!", "project", true),
                ("projects/Website relaunch", "website-relaunch-2", true),
                ("projects/b", "website-relaunch", false),
                ("projects/website-relaunch", "website-relaunch-3", true),
            ]
        );
    }

    #[test]
    fn r_3_1_39_the_first_non_empty_project_token_counts() {
        // R-3.1.39: "first one with a non-empty value"; a blank value is no project.
        let notes = [
            project("web/index.md", Some("web"), "Web"),
            project("projects/ops/index.md", Some("ops"), "Ops"),
        ];
        let (p, _) = resolve(&notes);
        let n = parsed(
            "web/a.md",
            "- [ ] x @project() @project(ops)
- [ ] y @project( )
- [ ] z @project( ops )
",
        );
        let m: Vec<_> = (0..3).map(|i| p.project_of(&n, i).unwrap()).collect();
        assert_eq!(
            (m[0].key.as_str(), m[0].source),
            ("ops", ProjectSource::Token)
        );
        assert_eq!(
            (m[1].key.as_str(), m[1].source),
            ("web", ProjectSource::Location)
        );
        assert_eq!((m[2].key.as_str(), m[2].resolved), ("ops", true));
    }

    #[test]
    fn r_3_1_39_token_then_location_then_none_and_r_3_1_40_subtasks_inherit() {
        // R-3.1.39 R-3.1.40
        let notes = [
            project("web/index.md", Some("web"), "Web"),
            project("projects/ops/index.md", Some("ops"), "Ops"),
        ];
        let (p, _) = resolve(&notes);
        let inside = parsed(
            "web/meeting.md",
            "- [ ] located\n- [ ] token @project(ops)\n  - [ ] child\n    - [ ] grandchild @project(web)\n- [ ] unknown @project(nope)\n- [ ] [[Ops]] link only\n",
        );
        let m: Vec<_> = (0..inside.tasks.len())
            .map(|i| p.project_of(&inside, i).unwrap())
            .collect();
        assert_eq!(
            (m[0].key.as_str(), m[0].source),
            ("web", ProjectSource::Location)
        );
        assert_eq!(
            (m[1].key.as_str(), m[1].source),
            ("ops", ProjectSource::Token)
        );
        assert_eq!(
            (m[2].key.as_str(), m[2].source),
            ("ops", ProjectSource::Parent)
        );
        assert_eq!(
            (m[3].key.as_str(), m[3].source),
            ("web", ProjectSource::Token)
        );
        assert_eq!((m[4].key.as_str(), m[4].resolved), ("nope", false));
        assert_eq!(
            (m[5].key.as_str(), m[5].source),
            ("web", ProjectSource::Location)
        );
        let daily = parsed(
            "daily/2026-11-25.md",
            "- [ ] loose [[Ops]]\n- [ ] p @project(ops)\n",
        );
        assert_eq!(p.project_of(&daily, 0), None);
        assert!(p.project_of(&daily, 1).unwrap().resolved);
        assert_eq!(p.project_of(&daily, 9), None);
        let json = serde_json::to_value(p.project_of(&daily, 1).unwrap()).unwrap();
        assert_eq!(json["source"], "token");
        assert_eq!(serde_json::to_value(&p).unwrap()["list"][0]["key"], "ops");
        let issue = serde_json::to_value(ProjectIssue::InvalidKey {
            note: VaultPath::new("a.md").unwrap(),
            key: "x".into(),
        })
        .unwrap();
        assert_eq!(issue["kind"], "invalid_key");
    }
}
