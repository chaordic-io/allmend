//! A new project (R-3.3.58, 06 "New project"): one implementation of its folder, key and
//! `index.md`, for the CLI, the app and MCP alike.

use super::set::NoteSet;
use super::{Changes, OpError, OpOutcome};
use crate::paths::VaultPath;
use crate::project::ProjectKey;

/// A project to create: its folder's `index.md`, the key it is planned to get, and the note's
/// whole text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    /// `<projects folder>/<name>/index.md`.
    pub path: VaultPath,
    /// The project key: the one given, else the one its folder name gives (R-3.1.38).
    pub key: String,
    /// The note's text: the name as its heading, after a frontmatter `key:` only when a key was
    /// given or the folder's key is taken (R-3.3.58).
    pub content: String,
}

/// Plans a new project named `name` in `set`'s projects folder (R-3.3.58): the folder
/// `<projects>/<name>/` with an `index.md` titled `# <name>`, the name's unportable characters
/// replaced in the folder's name; with `key`, or when the key the folder's name gives is taken
/// already, the key is written into its frontmatter.
///
/// # Errors
/// [`OpError::InvalidHeading`] for a name that is not one non-empty line;
/// [`OpError::InvalidKey`] and [`OpError::KeyTaken`] for the key; [`OpError::Exists`] when a
/// project has that name (its title, folder name or key, ignoring case and accents) or a note
/// is in that folder already, ignoring letter case (R-3.1.3); a path that cannot be built.
pub fn plan_project(
    set: &NoteSet<'_>,
    name: &str,
    key: Option<&str>,
) -> Result<NewProject, OpError> {
    let name = name.trim();
    if name.is_empty() || name.contains(['\n', '\r']) {
        return Err(OpError::InvalidHeading(name.to_owned()));
    }
    let folder = set.projects_dir();
    let path_of = |stem: &str| folder.join(&format!("{stem}/index.md"));
    let path = match super::relocate::portable_stem(name) {
        Some(stem) => path_of(&stem)?,
        None => free_untitled(set, path_of)?,
    };
    let projects = set.projects();
    if let Some(p) = projects.by_name(name) {
        return Err(OpError::Exists(p.note.clone()));
    }
    if let Some(existing) = in_folder(set, &path) {
        return Err(OpError::Exists(existing));
    }
    let stem = path
        .parent()
        .map_or_else(String::new, |f| f.file_name().to_owned());
    let planned = key.map_or_else(|| projects.free_key(&stem), str::to_owned);
    ProjectKey::new(&planned).map_err(|_| OpError::InvalidKey(planned.clone()))?;
    if projects.by_key(&planned).is_some() {
        return Err(OpError::KeyTaken(planned));
    }
    // R-3.3.58: `key:` is written when one is given, and when the key the folder's name gives
    // is taken already: without it, path-order numbering (R-3.1.38) could hand the new project
    // the other's key and renumber that one.
    let written = key.is_some() || planned != crate::project::key_from_title(&stem);
    let content = if written {
        format!(
            "---\nkey: {}\n---\n# {name}\n",
            crate::format::yaml_scalar(&planned)
        )
    } else {
        format!("# {name}\n")
    };
    Ok(NewProject {
        path,
        key: planned,
        content,
    })
}

/// A note already in the folder of `index` (ignoring letter case, R-3.1.3), if any.
fn in_folder(set: &NoteSet<'_>, index: &VaultPath) -> Option<VaultPath> {
    set.note_in_folder(&index.parent()?).map(|n| n.path.clone())
}

/// The first of `Untitled`, `Untitled 2`, … whose folder holds no note yet (ignoring letter
/// case, R-3.1.3), for a name with no character a file name can use (R-3.3.58), so the new
/// project takes in no other notes.
fn free_untitled(
    set: &NoteSet<'_>,
    path_of: impl Fn(&str) -> Result<VaultPath, crate::paths::PathError>,
) -> Result<VaultPath, OpError> {
    let untitled = super::relocate::UNTITLED;
    let mut k = 1u32;
    loop {
        let stem = if k == 1 {
            untitled.to_owned()
        } else {
            format!("{untitled} {k}")
        };
        let path = path_of(&stem)?;
        if in_folder(set, &path).is_none() {
            return Ok(path);
        }
        k += 1;
    }
}

/// Creates the planned project note, checking again against `set` (the operation may be
/// retried on newer notes).
///
/// # Errors
/// As [`plan_project`].
pub fn create_project(set: &NoteSet<'_>, plan: &NewProject) -> Result<OpOutcome, OpError> {
    if let Some(existing) = in_folder(set, &plan.path) {
        return Err(OpError::Exists(existing));
    }
    if set.projects().by_key(&plan.key).is_some() {
        return Err(OpError::KeyTaken(plan.key.clone()));
    }
    let mut changes = Changes::default();
    changes.create(&plan.path, &plan.content);
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::format::ParsedNote;

    fn set_of(notes: &[ParsedNote]) -> NoteSet<'_> {
        NoteSet::new(notes, VaultPath::new("Inbox.md").unwrap())
    }

    /// A set whose projects folder is `folder`.
    fn set_in<'a>(notes: &'a [ParsedNote], folder: &str) -> NoteSet<'a> {
        NoteSet::configured(
            notes,
            VaultPath::new("Inbox.md").unwrap(),
            &VaultPath::new(folder).unwrap(),
        )
    }

    #[test]
    fn r_3_3_58_a_project_folder_from_a_name() {
        let notes = Vec::new();
        let set = set_of(&notes);
        let p = plan_project(&set, "Website: relaunch", None).unwrap();
        assert_eq!(p.path.as_str(), "projects/Website- relaunch/index.md");
        assert_eq!(p.key, "website-relaunch");
        assert_eq!(p.content, "# Website: relaunch\n");
        let keyed = plan_project(&set, "Web", Some("web-1")).unwrap();
        assert_eq!(keyed.content, "---\nkey: web-1\n---\n# Web\n");
        let dots = plan_project(&set, "...", None).unwrap();
        assert_eq!(dots.path.as_str(), "projects/Untitled/index.md");
        assert_eq!(dots.content, "# ...\n");
        let other = plan_project(&set_in(&notes, "work/clients"), "Acme", None).unwrap();
        assert_eq!(other.path.as_str(), "work/clients/Acme/index.md");
        assert!(matches!(
            plan_project(&set, " ", None),
            Err(OpError::InvalidHeading(_))
        ));
        assert!(matches!(
            plan_project(&set, "X", Some("bad key")),
            Err(OpError::InvalidKey(_))
        ));
        let out = create_project(&set, &p).unwrap();
        assert_eq!(out.changes.len(), 1);
    }

    #[test]
    fn r_3_1_3_a_folder_differing_only_in_case_is_taken() {
        let notes = vec![ParsedNote::parse(
            VaultPath::new("projects/Website relaunch/notes.md").unwrap(),
            "# Notes\n".to_owned(),
        )];
        let set = set_of(&notes);
        // The folder is a project already (R-3.1.36), named like it ignoring case.
        let err = plan_project(&set, "website relaunch", None).unwrap_err();
        assert_eq!(
            err,
            OpError::Exists(VaultPath::new("projects/Website relaunch/index.md").unwrap())
        );
        // A folder with a note in it, differing in case, whose project the name does not name
        // (`OLD?` gives the folder `OLD-`): the folder is taken all the same. (The projects
        // folder is now always the set's own, so the folder is in it; see plan_project.)
        let notes = vec![ParsedNote::parse(
            VaultPath::new("archive/old-/notes.md").unwrap(),
            "# Notes\n".to_owned(),
        )];
        let err = plan_project(&set_in(&notes, "archive"), "OLD?", None).unwrap_err();
        assert_eq!(
            err,
            OpError::Exists(VaultPath::new("archive/old-/notes.md").unwrap())
        );
    }

    #[test]
    fn r_3_3_58_a_project_of_that_name_or_key_is_taken() {
        // R-3.3.58: names compare ignoring case and accents, with the title, folder or key.
        let notes = vec![ParsedNote::parse(
            VaultPath::new("clients/acme/index.md").unwrap(),
            "---\ntype: project\nkey: acme-co\ntitle: Café Plans\n---\n# Café Plans\n".to_owned(),
        )];
        let set = set_of(&notes);
        for name in ["cafe plans", "ACME-CO"] {
            assert!(
                matches!(plan_project(&set, name, None), Err(OpError::Exists(_))),
                "{name}"
            );
        }
        assert!(matches!(
            plan_project(&set, "Other", Some("acme-co")),
            Err(OpError::KeyTaken(_))
        ));
    }

    #[test]
    fn r_3_3_58_a_taken_folder_key_is_written() {
        // Regression (review question, answered "as recommended." 2026-11-27): an existing
        // folder `projects/website-relaunch/` holds the generated key `website-relaunch`. A new
        // project "Website relaunch" sorts before it in path order (`W` < `w`), so without a
        // written key it would take `website-relaunch` and renumber the old project.
        let notes = vec![ParsedNote::parse(
            VaultPath::new("projects/website-relaunch/a.md").unwrap(),
            "# A\n".to_owned(),
        )];
        let set = set_of(&notes);
        let p = plan_project(&set, "Website relaunch", None).unwrap();
        assert_eq!(p.path.as_str(), "projects/Website relaunch/index.md");
        assert_eq!(p.key, "website-relaunch-2");
        assert_eq!(
            p.content,
            "---\nkey: website-relaunch-2\n---\n# Website relaunch\n"
        );
        // Written, the keys resolve as planned and reported: nothing is renumbered.
        let out = create_project(&set, &p).unwrap();
        let crate::ops::FileChange::Create { content, .. } = &out.changes[0] else {
            panic!("{:?}", out.changes);
        };
        let mut after = notes.clone();
        after.push(ParsedNote::parse(p.path.clone(), content.clone()));
        let set = set_of(&after);
        let projects = set.projects();
        assert_eq!(projects.by_key("website-relaunch-2").unwrap().note, p.path);
        assert_eq!(
            projects.by_key("website-relaunch").unwrap().folder.as_str(),
            "projects/website-relaunch"
        );
    }

    #[test]
    fn r_3_3_58_untitled_is_numbered_when_taken() {
        // R-3.3.58 (docs/decisions/2026-11-27-untitled-project-file-names.md): a name with no
        // character a file name can use gives `Untitled`, numbered when the folder holds a note.
        let notes = vec![
            ParsedNote::parse(
                VaultPath::new("projects/Untitled/notes.md").unwrap(),
                "# y\n",
            ),
            ParsedNote::parse(
                VaultPath::new("projects/untitled 2/index.md").unwrap(),
                "# z\n",
            ),
        ];
        let set = set_of(&notes);
        let folder = plan_project(&set, ". .", None).unwrap();
        assert_eq!(folder.path.as_str(), "projects/Untitled 3/index.md");
    }

    proptest! {
        // R-3.3.58: every non-blank one-line name gives a valid project path in the folder.
        #[test]
        fn every_name_gives_a_valid_path(name in "[^\\n\\r]{1,40}") {
            prop_assume!(!name.trim().is_empty());
            let notes = Vec::new();
            let set = set_of(&notes);
            match plan_project(&set, &name, None) {
                Ok(p) => {
                    prop_assert!(p.path.is_markdown());
                    prop_assert_eq!(p.path.file_name(), "index.md");
                    prop_assert!(p.path.as_str().starts_with("projects/"));
                    prop_assert_eq!(p.path.as_str().matches('/').count(), 2);
                }
                // A key made from the name is always valid; only a reserved name can refuse.
                Err(OpError::Path(_)) => {}
                Err(e) => prop_assert!(false, "{e}"),
            }
        }
    }
}
