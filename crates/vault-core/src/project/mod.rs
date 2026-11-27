//! Which project a task belongs to (R-3.1.36 to R-3.1.40).
//!
//! [`Projects::resolve`] finds the projects among a vault's notes: the folders directly in the
//! projects folder, any other folder whose `index.md` has `type: project`, and their nesting. [`Projects::project_of`] answers which project a task belongs to: its own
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
    /// Its note: `<folder>/index.md`, which may not exist yet ([`Project::has_index`]).
    pub note: VaultPath,
    /// Whether `note` exists.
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

/// The name of the direct subfolder of `projects_dir` that holds `path` at any depth: the
/// folder that makes it part of a project (R-3.1.36). A note directly in `projects_dir`, or
/// outside it, has none.
pub(crate) fn projects_subfolder<'a>(path: &'a VaultPath, projects_dir: &str) -> Option<&'a str> {
    path.as_str()
        .strip_prefix(projects_dir)
        .and_then(|r| r.strip_prefix('/'))
        .and_then(|rest| rest.split_once('/'))
        .map(|(first, _)| first)
}

/// Whether `folder` is `path`'s folder or one above it.
fn is_inside(path: &VaultPath, folder: &VaultPath) -> bool {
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
    /// Finds the projects among `notes` (R-3.1.36 to R-3.1.38): every direct subfolder of
    /// `projects_dir` that holds a note (at any depth), and every other folder whose `index.md`
    /// has `type: project`. Returns them with the problems found. Explicit valid keys (`key:` in
    /// `index.md`) are taken first, in path order; then projects without one get a key from
    /// their folder's name, made unique with `-2`, `-3`, … .
    #[must_use]
    pub fn resolve(notes: &[Note], projects_dir: &VaultPath) -> (Projects, Vec<ProjectIssue>) {
        // Each folder's index note, its name compared ignoring letter case (R-3.1.3), so
        // `Index.md` is the index and no second `index.md` is ever created next to it.
        let mut index_of: BTreeMap<String, &Note> = BTreeMap::new();
        for n in notes {
            if is_index(&n.path) {
                let folder = folder_of(&n.path).map_or_else(String::new, |f| f.case_key());
                index_of.entry(folder).or_insert(n);
            }
        }
        let mut folders: BTreeSet<VaultPath> = BTreeSet::new();
        for n in notes {
            if let Some(first) = projects_subfolder(&n.path, projects_dir.as_str())
                && let Ok(folder) = VaultPath::new(&format!("{projects_dir}/{first}"))
            {
                folders.insert(folder);
            }
            // The projects folder itself is never a project: notes directly in it belong to
            // none (R-3.1.36).
            if is_index(&n.path)
                && n.is_project()
                && let Some(folder) = folder_of(&n.path)
                && folder.case_key() != projects_dir.case_key()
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
        let mut source = None;
        let mut current = Some(task);
        while let Some(i) = current {
            let (key, parent) = step(i)?;
            if let Some(key) = key {
                let key = key.trim().to_owned();
                let resolved = self.by_key(&key).is_some();
                let source = source.unwrap_or(ProjectSource::Token);
                return Some(Membership {
                    key,
                    source,
                    resolved,
                });
            }
            source = Some(ProjectSource::Parent);
            current = parent;
        }
        let p = self.project_at(path)?;
        Some(Membership {
            key: p.key.as_str().to_owned(),
            source: ProjectSource::Location,
            resolved: true,
        })
    }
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
        Projects::resolve(&notes, &VaultPath::new("projects").unwrap())
    }

    fn keys(p: &Projects) -> Vec<&str> {
        p.list.iter().map(|x| x.key.as_str()).collect()
    }

    #[test]
    fn r_3_1_36_projects_are_folders_with_an_escape_hatch_and_nesting() {
        // R-3.1.36 (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md):
        // every direct subfolder of `projects/` holding a note is a project, with or without an
        // index.md; any other folder whose index.md has `type: project` is one too; a note with
        // `type: project` that is not a folder's index.md is not a project (Q1); notes directly
        // in `projects/` are in no project (Q4); folders inside a project are plain (Q3) unless
        // their own index.md says `type: project`.
        let notes = [
            parsed("projects/Website/plan.md", "# Plan\n"),
            parsed("projects/Website/Design/mock.md", "# Mock\n"),
            parsed(
                "projects/Home move/index.md",
                "---\ntitle: Moving house\nstatus: active\n---\n# Whatever\n",
            ),
            project("acme/index.md", Some("acme"), "Acme"),
            project("acme/mobile/index.md", Some("mobile"), "Mobile app"),
            project("projects/Single.md", Some("single"), "Single"),
            project("index.md", Some("root"), "Root"),
            parsed("acme/meeting.md", "# Meeting\n"),
            parsed("notes/index.md", "# Not a project\n"),
        ];
        let (p, issues) = resolve(&notes);
        assert_eq!(issues, []);
        assert_eq!(keys(&p), ["acme", "mobile", "home-move", "website"]);
        let web = p.by_key("website").unwrap();
        assert_eq!(web.title, "Website");
        assert_eq!(web.folder.as_str(), "projects/Website");
        assert_eq!(web.note.as_str(), "projects/Website/index.md");
        assert!(!web.has_index);
        assert!(web.key_generated);
        let home = p.by_key("home-move").unwrap();
        assert_eq!(home.title, "Moving house");
        assert!(home.has_index);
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
        assert_eq!(
            at("projects/Website/Design/mock.md").as_deref(),
            Some("website")
        );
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
        // The projects folder's own index.md, even with `type: project`, is a plain note there.
        let mut with_root = notes.to_vec();
        with_root.push(project("projects/index.md", None, "All"));
        with_root.push(parsed("projects/Loose.md", "# Loose\n"));
        let (p, _) = resolve(&with_root);
        assert_eq!(keys(&p), ["acme", "mobile", "home-move", "website"]);
        assert_eq!(p.by_key("website").unwrap().parent, None);
        assert_eq!(
            p.project_at(&VaultPath::new("projects/Loose.md").unwrap()),
            None
        );
    }

    #[test]
    fn r_3_1_3_an_index_note_spelled_in_another_case_is_the_index() {
        // R-3.1.3: `Index.md` is the folder's index note; its fields count and it is the note
        // writes go to, so no clashing `index.md` is created next to it.
        let notes = [parsed(
            "projects/Site/Index.md",
            "---\nkey: site-x\ntitle: Site X\n---\n# Site\n",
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
            parsed("projects/Café/a.md", "x\n"),
            parsed(
                "projects/web/index.md",
                "---\ntitle: Website relaunch\nkey: wr\n---\n",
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
            parsed("projects/Website relaunch/a.md", "x\n"),
            project("projects/b/index.md", Some("website-relaunch"), "Other"),
            parsed("projects/website-relaunch/c.md", "x\n"),
            parsed("projects/!!!/d.md", "x\n"),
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
