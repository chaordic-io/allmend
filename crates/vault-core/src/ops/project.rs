// SPDX-License-Identifier: AGPL-3.0-or-later
//! Projects as folders (R-3.1.36): a new project (R-3.3.58, 06 "New project") and marking or
//! unmarking a folder (R-3.10.22). One implementation of the folder, the key and the
//! `index.md`'s `type: project`, for the CLI, the app and MCP alike
//! (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).

use super::set::NoteSet;
use super::{Changes, OpError, OpOutcome};
use crate::format::{Edit, ParsedNote};
use crate::model::Span;
use crate::paths::VaultPath;
use crate::project::{ProjectKey, ProjectStatus, is_index, key_from_title};

/// A project to create: its folder's `index.md`, the key it is planned to get, and the note's
/// whole text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    /// `<folder>/<name>/index.md`.
    pub path: VaultPath,
    /// The project key: the one given, else the one its folder name gives (R-3.1.38).
    pub key: String,
    /// The note's text: a frontmatter with `type: project` (and `key:` only when a key was
    /// given or the folder's key is taken, R-3.3.58), then the name as its heading.
    pub content: String,
}

/// The frontmatter a new project note starts with (R-3.3.58, R-3.10.22): `type: project`, and
/// `key:` when one is to be written.
fn project_frontmatter(key: Option<&str>) -> String {
    match key {
        Some(k) => format!(
            "---\ntype: project\nkey: {}\n---\n",
            crate::format::yaml_scalar(k)
        ),
        None => "---\ntype: project\n---\n".to_owned(),
    }
}

/// The key to write into a project made from the folder named `folder_name`, if any: the free
/// key when the one the folder's name gives is taken already (R-3.3.58). Without it,
/// path-order numbering (R-3.1.38) could hand the new project the other's key and renumber
/// that one.
fn key_to_write(set: &NoteSet<'_>, folder_name: &str) -> Option<String> {
    let free = set.projects().free_key(folder_name);
    (free != key_from_title(folder_name)).then_some(free)
}

/// Plans a new project named `name` in `folder` (`None`: the vault's root; R-3.3.58): the
/// folder `<folder>/<name>/` with an `index.md` marked `type: project` and titled `# <name>`,
/// the name's unportable characters replaced in the folder's name; with `key`, or when the key
/// the folder's name gives is taken already, the key is written into its frontmatter.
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
    folder: Option<&VaultPath>,
) -> Result<NewProject, OpError> {
    let name = name.trim();
    if name.is_empty() || name.contains(['\n', '\r']) {
        return Err(OpError::InvalidHeading(name.to_owned()));
    }
    let path_of = |stem: &str| {
        let rel = format!("{stem}/index.md");
        match folder {
            Some(f) => f.join(&rel),
            None => VaultPath::new(&rel),
        }
    };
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
    // is taken already (see `key_to_write`).
    let written = key.is_some() || planned != key_from_title(&stem);
    let content = format!(
        "{}# {name}\n",
        project_frontmatter(written.then_some(planned.as_str()))
    );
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

/// The project whose folder is `folder` (letter case ignored, R-3.1.3), if any.
fn project_of_folder<'s>(
    set: &'s NoteSet<'_>,
    folder: &VaultPath,
) -> Option<&'s crate::project::Project> {
    set.projects()
        .list
        .iter()
        .find(|p| p.folder.case_key() == folder.case_key())
}

/// `folder`'s index note (`index.md`, ignoring letter case, R-3.1.3): the first in path order.
fn index_in<'a>(set: &NoteSet<'a>, folder: &VaultPath) -> Option<&'a ParsedNote> {
    set.notes().iter().copied().find(|n| {
        is_index(&n.path)
            && n.path
                .parent()
                .is_some_and(|p| p.case_key() == folder.case_key())
    })
}

/// Whether `at` is where a line of `text` starts: its start (after a leading BOM, R-3.1.4),
/// just after a line break, or its end.
fn at_line_start(text: &str, at: usize) -> bool {
    at == 0
        || at == text.len()
        || at == crate::format::bom_len(text)
        || text.as_bytes().get(at - 1) == Some(&b'\n')
}

/// The one edit that turns `old` into `new`: the whole lines between their common start and
/// common end, so a change of a few lines rewrites only those lines and the edit stays
/// line-local (R-3.1.41): it starts and ends where lines start, in both texts.
pub(crate) fn edit_between(old: &str, new: &str) -> Edit {
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    // The common start is the same bytes in both texts, so it starts a line in both or neither.
    while !at_line_start(old, start) {
        start -= 1;
    }
    let max_end = old.len().min(new.len()) - start;
    let mut end = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max_end)
        .take_while(|(a, b)| a == b)
        .count();
    while end > 0 && !(at_line_start(old, old.len() - end) && at_line_start(new, new.len() - end)) {
        end -= 1;
    }
    Edit::replace(
        Span::new(start, old.len() - end),
        &new[start..new.len() - end],
    )
}

/// Makes `folder` a project (R-3.10.22, R-3.1.36): writes `type: project` into its `index.md`
/// (a frontmatter is added when the note has none), or creates the `index.md` with that
/// frontmatter and `# <folder name>` when the folder has none. `key:` is written only when the
/// key the folder's name gives is taken and the note has no `key:` (as R-3.3.58). One change,
/// rewriting only those lines. The caller refuses the vault's root, hidden folders and the
/// views and attachments folders, which a [`NoteSet`] does not know.
///
/// # Errors
/// [`OpError::AlreadyProject`]; [`OpError::OtherType`] for an `index.md` whose `type:` names
/// something else, which is left as it is (an empty `type:` counts as unset and becomes
/// `type: project`); [`OpError::Format`] for a frontmatter that cannot
/// be edited (invalid YAML, a layout the line edit cannot handle).
pub fn mark_project(set: &NoteSet<'_>, folder: &VaultPath) -> Result<OpOutcome, OpError> {
    if project_of_folder(set, folder).is_some() {
        return Err(OpError::AlreadyProject(folder.clone()));
    }
    let name = folder.file_name();
    let key = key_to_write(set, name);
    let mut changes = Changes::default();
    match index_in(set, folder) {
        None => {
            let path = folder.join("index.md")?;
            changes.create(
                &path,
                &format!("{}# {name}\n", project_frontmatter(key.as_deref())),
            );
        }
        Some(note) => {
            // An empty `type:` (no value, or `""`) counts as unset and is overwritten
            // (R-3.10.22); any other value names something else and is refused.
            if let Some(fm) = &note.frontmatter
                && fm.error.is_none()
                && (fm.fields.contains_key("type") || fm.key_entry("type").is_some())
                && !fm
                    .fields
                    .get("type")
                    .is_some_and(|v| v.is_null() || v.as_str().is_some_and(str::is_empty))
            {
                let kind = fm
                    .fields
                    .get("type")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                return Err(OpError::OtherType {
                    note: note.path.clone(),
                    kind,
                });
            }
            let typed = note.apply(&[note.set_frontmatter_field("type", "project")?])?;
            let typed_note = ParsedNote::parse(note.path.clone(), typed);
            let has_key = typed_note
                .frontmatter
                .as_ref()
                .is_some_and(|f| f.fields.contains_key("key"));
            let text = match key.filter(|_| !has_key) {
                Some(k) => typed_note.apply(&[typed_note.set_frontmatter_field("key", &k)?])?,
                None => typed_note.source().to_owned(),
            };
            changes.edit(&note.path, edit_between(note.source(), &text));
        }
    }
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// Makes the project `folder` a plain folder again (R-3.10.22): removes the `type: project`
/// line from its `index.md`, and the frontmatter when nothing else is left in it, keeping the
/// note, its tasks and its other keys. One change, rewriting only those lines.
///
/// # Errors
/// [`OpError::NotAProject`]; [`OpError::Format`] when the `type:` line cannot be removed on
/// its own.
pub fn unmark_project(set: &NoteSet<'_>, folder: &VaultPath) -> Result<OpOutcome, OpError> {
    let project =
        project_of_folder(set, folder).ok_or_else(|| OpError::NotAProject(folder.clone()))?;
    let note = set.note(&project.note)?;
    let edit = remove_type_line(note)?;
    let mut changes = Changes::default();
    changes.edit(&note.path, edit);
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// The edit that removes the note's `type:` line (R-3.10.22, R-3.10.43), and the frontmatter
/// when nothing else is left in it, checked to read back with no `type:` and every other field
/// as it was.
///
/// # Errors
/// [`OpError::Format`] when the note has no `type:` line that can be removed so.
pub(crate) fn remove_type_line(note: &ParsedNote) -> Result<Edit, OpError> {
    let unrepresentable = || {
        OpError::Format(crate::format::FormatError::Unrepresentable(
            "type".to_owned(),
        ))
    };
    let fm = note.frontmatter.as_ref().ok_or_else(unrepresentable)?;
    let entry = fm.key_entry("type").ok_or_else(unrepresentable)?;
    let src = note.source();
    let rest_blank = src[fm.yaml_span.start..entry.span.start].trim().is_empty()
        && src[entry.span.end..fm.yaml_span.end].trim().is_empty();
    let edit = if rest_blank {
        Edit::delete(fm.span)
    } else {
        Edit::delete(entry.span)
    };
    // The note must read back with no `type:` and every other field as it was.
    let after = ParsedNote::parse(note.path.clone(), note.apply(std::slice::from_ref(&edit))?);
    let mut kept = fm.fields.clone();
    kept.remove("type");
    let fields_kept = after
        .frontmatter
        .as_ref()
        .map_or(kept.is_empty(), |f| f.fields == kept);
    if after.note().note_type.is_some() || !fields_kept {
        return Err(unrepresentable());
    }
    Ok(edit)
}

/// Sets the project `folder`'s status (R-3.1.67): `status: <value>` in its `index.md`'s
/// frontmatter, that one line (R-3.1.31). A project already in that status (as R-3.1.67 reads
/// its `status:`) changes nothing.
///
/// # Errors
/// [`OpError::NotAProject`]; [`OpError::Format`] for a frontmatter that cannot be edited.
pub fn set_project_status(
    set: &NoteSet<'_>,
    folder: &VaultPath,
    status: ProjectStatus,
) -> Result<OpOutcome, OpError> {
    let project =
        project_of_folder(set, folder).ok_or_else(|| OpError::NotAProject(folder.clone()))?;
    if ProjectStatus::read(project.status.as_deref()) == Some(status) {
        return Ok(OpOutcome::default());
    }
    let note = set.note(&project.note)?;
    let text = note.apply(&[note.set_frontmatter_field("status", status.as_str())?])?;
    let mut changes = Changes::default();
    changes.edit(&note.path, edit_between(note.source(), &text));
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
    use crate::ops::FileChange;

    fn set_of(notes: &[ParsedNote]) -> NoteSet<'_> {
        NoteSet::new(notes, VaultPath::new("Inbox.md").unwrap())
    }

    fn note(path: &str, text: &str) -> ParsedNote {
        ParsedNote::parse(VaultPath::new(path).unwrap(), text.to_owned())
    }

    fn vp(path: &str) -> VaultPath {
        VaultPath::new(path).unwrap()
    }

    /// The text of the one file `out` writes, given the note's text before. An edit must be
    /// line-local (R-3.1.41).
    fn written(out: &OpOutcome, before: &str) -> (VaultPath, String) {
        assert_eq!(out.changes.len(), 1, "{:?}", out.changes);
        match &out.changes[0] {
            FileChange::Create { path, content } => (path.clone(), content.clone()),
            FileChange::Edit { path, edits } => {
                let note = ParsedNote::parse(path.clone(), before.to_owned());
                assert!(
                    crate::ops::line_local(&note, edits),
                    "{before:?}: {edits:?}"
                );
                (
                    path.clone(),
                    crate::format::apply_edits(before, edits).unwrap(),
                )
            }
        }
    }

    #[test]
    fn r_3_3_58_a_project_folder_from_a_name() {
        // R-3.3.58: in the folder asked for, the vault's root by default, marked `type: project`
        // (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md;
        // before it, in `projects/` and unmarked).
        let notes = Vec::new();
        let set = set_of(&notes);
        let p = plan_project(&set, "Website: relaunch", None, None).unwrap();
        assert_eq!(p.path.as_str(), "Website- relaunch/index.md");
        assert_eq!(p.key, "website-relaunch");
        assert_eq!(p.content, "---\ntype: project\n---\n# Website: relaunch\n");
        let keyed = plan_project(&set, "Web", Some("web-1"), None).unwrap();
        assert_eq!(
            keyed.content,
            "---\ntype: project\nkey: web-1\n---\n# Web\n"
        );
        let dots = plan_project(&set, "...", None, None).unwrap();
        assert_eq!(dots.path.as_str(), "Untitled/index.md");
        assert_eq!(dots.content, "---\ntype: project\n---\n# ...\n");
        let other = plan_project(&set, "Acme", None, Some(&vp("work/clients"))).unwrap();
        assert_eq!(other.path.as_str(), "work/clients/Acme/index.md");
        assert!(matches!(
            plan_project(&set, " ", None, None),
            Err(OpError::InvalidHeading(_))
        ));
        assert!(matches!(
            plan_project(&set, "X", Some("bad key"), None),
            Err(OpError::InvalidKey(_))
        ));
        let out = create_project(&set, &p).unwrap();
        let (path, content) = written(&out, "");
        assert_eq!(path, p.path);
        // Written, it is a project with the key planned.
        let after = vec![note(path.as_str(), &content)];
        let set = set_of(&after);
        let made = set.projects().by_key(&p.key).unwrap();
        assert_eq!(made.folder.as_str(), "Website- relaunch");
    }

    #[test]
    fn r_3_1_3_a_folder_differing_only_in_case_is_taken() {
        // A folder with a note in it, differing in case, is taken, marked or not (R-3.1.3).
        let notes = vec![note("Website relaunch/notes.md", "# Notes\n")];
        let set = set_of(&notes);
        let err = plan_project(&set, "website relaunch", None, None).unwrap_err();
        assert_eq!(err, OpError::Exists(vp("Website relaunch/notes.md")));
        // `OLD?` gives the folder `OLD-`, which `old-` holds already.
        let notes = vec![note("archive/old-/notes.md", "# Notes\n")];
        let err = plan_project(&set_of(&notes), "OLD?", None, Some(&vp("archive"))).unwrap_err();
        assert_eq!(err, OpError::Exists(vp("archive/old-/notes.md")));
    }

    #[test]
    fn r_3_3_58_a_project_of_that_name_or_key_is_taken() {
        // R-3.3.58: names compare ignoring case and accents, with the title, folder or key,
        // wherever the other project is.
        let notes = vec![note(
            "clients/acme/index.md",
            "---\ntype: project\nkey: acme-co\ntitle: Café Plans\n---\n# Café Plans\n",
        )];
        let set = set_of(&notes);
        for name in ["cafe plans", "ACME-CO", "Acme"] {
            assert!(
                matches!(
                    plan_project(&set, name, None, None),
                    Err(OpError::Exists(_))
                ),
                "{name}"
            );
        }
        assert!(matches!(
            plan_project(&set, "Other", Some("acme-co"), None),
            Err(OpError::KeyTaken(_))
        ));
    }

    #[test]
    fn r_3_3_58_a_taken_folder_key_is_written() {
        // Regression (review question, answered "as recommended." 2026-11-27): an existing
        // project `website-relaunch/` holds the generated key `website-relaunch`. A new
        // project "Website relaunch" sorts before it in path order (`W` < `w`), so without a
        // written key it would take `website-relaunch` and renumber the old project.
        let notes = vec![note(
            "website-relaunch/index.md",
            "---\ntype: project\n---\n# A\n",
        )];
        let set = set_of(&notes);
        let p = plan_project(&set, "Website relaunch", None, None).unwrap();
        assert_eq!(p.path.as_str(), "Website relaunch/index.md");
        assert_eq!(p.key, "website-relaunch-2");
        assert_eq!(
            p.content,
            "---\ntype: project\nkey: website-relaunch-2\n---\n# Website relaunch\n"
        );
        // Written, the keys resolve as planned and reported: nothing is renumbered.
        let (path, content) = written(&create_project(&set, &p).unwrap(), "");
        let mut after = notes.clone();
        after.push(ParsedNote::parse(path, content));
        let set = set_of(&after);
        let projects = set.projects();
        assert_eq!(projects.by_key("website-relaunch-2").unwrap().note, p.path);
        assert_eq!(
            projects.by_key("website-relaunch").unwrap().folder.as_str(),
            "website-relaunch"
        );
    }

    #[test]
    fn r_3_1_67_set_project_status_writes_only_the_status_line() {
        // R-3.1.67: `status:` replaced or added in the frontmatter, nothing else; the same status
        // (as read, ignoring case; missing is active) writes nothing; a plain folder is refused.
        let notes = vec![
            note(
                "Trip/index.md",
                "---\ntype: project\nkey: trip\nstatus: active # going\n---\n# Trip\n- [ ] Book\n",
            ),
            note("Party/index.md", "---\ntype: project\n---\n# Party\n"),
            note(
                "Old/index.md",
                "---\ntype: project\nstatus: Archived\n---\n# Old\n",
            ),
            note("Plain/notes.md", "# Notes\n"),
        ];
        let set = set_of(&notes);
        // The one edit of the one file, over whole lines (R-3.1.41, as `mark_project`'s).
        let written = |out: &OpOutcome, before: &str| -> (VaultPath, String) {
            let [FileChange::Edit { path, edits }] = out.changes.as_slice() else {
                panic!("one edit expected: {:?}", out.changes);
            };
            let starts: Vec<usize> = ParsedNote::parse(path.clone(), before.to_owned())
                .lines()
                .iter()
                .map(|l| l.start)
                .chain([before.len()])
                .collect();
            assert!(
                edits.len() == 1
                    && starts.contains(&edits[0].range.start)
                    && starts.contains(&edits[0].range.end),
                "{edits:?}"
            );
            (
                path.clone(),
                crate::format::apply_edits(before, edits).unwrap(),
            )
        };
        let (path, text) = written(
            &set_project_status(&set, &vp("Trip"), ProjectStatus::Archived).unwrap(),
            notes[0].source(),
        );
        assert_eq!(path.as_str(), "Trip/index.md");
        assert_eq!(
            text,
            "---\ntype: project\nkey: trip\nstatus: archived\n---\n# Trip\n- [ ] Book\n"
        );
        let (_, text) = written(
            &set_project_status(&set, &vp("party"), ProjectStatus::Done).unwrap(),
            notes[1].source(),
        );
        assert_eq!(text, "---\ntype: project\nstatus: done\n---\n# Party\n");
        for (folder, status) in [
            ("Party", ProjectStatus::Active),
            ("Old", ProjectStatus::Archived),
        ] {
            let out = set_project_status(&set, &vp(folder), status).unwrap();
            assert!(out.changes.is_empty(), "{folder}");
        }
        assert!(matches!(
            set_project_status(&set, &vp("Plain"), ProjectStatus::Done),
            Err(OpError::NotAProject(_))
        ));
    }

    #[test]
    fn r_3_3_58_untitled_is_numbered_when_taken() {
        // R-3.3.58 (docs/decisions/2026-11-27-untitled-project-file-names.md): a name with no
        // character a file name can use gives `Untitled`, numbered when the folder holds a note.
        let notes = vec![
            note("work/Untitled/notes.md", "# y\n"),
            note("work/untitled 2/index.md", "# z\n"),
        ];
        let set = set_of(&notes);
        let folder = plan_project(&set, ". .", None, Some(&vp("work"))).unwrap();
        assert_eq!(folder.path.as_str(), "work/Untitled 3/index.md");
    }

    #[test]
    fn r_3_10_22_mark_creates_the_index_md_when_missing() {
        // R-3.10.22: a folder without index.md gets one holding the frontmatter and
        // `# <folder name>`; it is then a project with the folder's key.
        let notes = vec![note("work/Acme/meeting.md", "# Meeting\n- [ ] Call\n")];
        let set = set_of(&notes);
        let out = mark_project(&set, &vp("work/Acme")).unwrap();
        let (path, content) = written(&out, "");
        assert_eq!(path.as_str(), "work/Acme/index.md");
        assert_eq!(content, "---\ntype: project\n---\n# Acme\n");
        let mut after = notes.clone();
        after.push(ParsedNote::parse(path, content));
        let set = set_of(&after);
        let p = set.projects().by_key("acme").unwrap();
        assert_eq!(p.folder.as_str(), "work/Acme");
        assert_eq!(
            set.projects()
                .project_of(after.first().unwrap(), 0)
                .unwrap()
                .key,
            "acme"
        );
        // An empty folder too (no note in it at all).
        let none = Vec::new();
        let (path, _) = written(&mark_project(&set_of(&none), &vp("Empty")).unwrap(), "");
        assert_eq!(path.as_str(), "Empty/index.md");
    }

    #[test]
    fn r_3_10_22_mark_writes_only_the_type_line() {
        // R-3.10.22: the line is added to an existing frontmatter (before its closing fence),
        // or a frontmatter is added at the start; nothing else changes, unknown keys stay.
        let cases = [
            (
                "# Plans\nBody\n",
                "---\ntype: project\n---\n# Plans\nBody\n",
            ),
            (
                "---\ntags: [a, b]\nowner: me # comment\n---\n# Plans\n",
                "---\ntags: [a, b]\nowner: me # comment\ntype: project\n---\n# Plans\n",
            ),
            (
                "\u{feff}# Plans\n",
                "\u{feff}---\ntype: project\n---\n# Plans\n",
            ),
            (
                "---\nkey: mine\n---\n",
                "---\nkey: mine\ntype: project\n---\n",
            ),
            // Regression: a note starting with `-` got its frontmatter inserted inside its
            // first line, an edit that is not line-local (R-3.1.41).
            ("- [ ] Call\n", "---\ntype: project\n---\n- [ ] Call\n"),
            (
                "\u{feff}- [ ] Call\n",
                "\u{feff}---\ntype: project\n---\n- [ ] Call\n",
            ),
            ("--\n", "---\ntype: project\n---\n--\n"),
        ];
        for (before, after) in cases {
            let notes = vec![note("Plans/Index.md", before)];
            let out = mark_project(&set_of(&notes), &vp("Plans")).unwrap();
            let (path, text) = written(&out, before);
            assert_eq!(path.as_str(), "Plans/Index.md", "{before:?}");
            assert_eq!(text, after, "{before:?}");
        }
    }

    #[test]
    fn r_3_10_22_mark_writes_a_key_only_when_the_folder_key_is_taken() {
        // R-3.10.22 (as R-3.3.58): `acme` is held by another project, so the free key is
        // written; a note with a `key:` of its own keeps it.
        let notes = vec![
            note("x/index.md", "---\ntype: project\nkey: acme\n---\n# X\n"),
            note("work/Acme/index.md", "# Acme\n"),
            note("old/Acme/index.md", "---\nkey: mine\n---\n# Acme\n"),
            note("new/Acme/a.md", "# A\n"),
        ];
        let set = set_of(&notes);
        let (_, text) = written(
            &mark_project(&set, &vp("work/Acme")).unwrap(),
            notes[1].source(),
        );
        assert_eq!(text, "---\ntype: project\nkey: acme-2\n---\n# Acme\n");
        let (_, text) = written(
            &mark_project(&set, &vp("old/Acme")).unwrap(),
            notes[2].source(),
        );
        assert_eq!(text, "---\nkey: mine\ntype: project\n---\n# Acme\n");
        let (_, text) = written(&mark_project(&set, &vp("new/Acme")).unwrap(), "");
        assert_eq!(text, "---\ntype: project\nkey: acme-2\n---\n# Acme\n");
    }

    #[test]
    fn r_3_10_22_mark_refuses_a_project_and_another_type() {
        // R-3.10.22: a project already is refused; so is an index.md whose `type:` names
        // something else, which is left as it is (product owner 2026-11-28); invalid YAML is
        // not edited.
        let notes = vec![
            note("p/index.md", "---\ntype: project\n---\n"),
            note("s/index.md", "---\ntype: procedure\n---\n# Steps\n"),
            note("n/index.md", "---\ntype: [a]\n---\n"),
            note("bad/index.md", "---\na: [\n---\n"),
        ];
        let set = set_of(&notes);
        assert_eq!(
            mark_project(&set, &vp("P")).unwrap_err(),
            OpError::AlreadyProject(vp("P"))
        );
        assert_eq!(
            mark_project(&set, &vp("s")).unwrap_err(),
            OpError::OtherType {
                note: vp("s/index.md"),
                kind: "procedure".into()
            }
        );
        assert!(matches!(
            mark_project(&set, &vp("n")).unwrap_err(),
            OpError::OtherType { kind, .. } if kind.is_empty()
        ));
        assert!(matches!(
            mark_project(&set, &vp("bad")).unwrap_err(),
            OpError::Format(_)
        ));
        assert_ne!(OpError::AlreadyProject(vp("p")).to_string(), "");
    }

    #[test]
    fn r_3_10_22_mark_treats_an_empty_type_as_unset() {
        // R-3.10.22 (product owner 2026-11-28, review question vault-core-format#4): a `type:`
        // with no value, or `""`, counts as unset; marking writes `type: project` into that
        // line and changes nothing else.
        for (before, after) in [
            (
                "---\ntype:\n---\n# Acme\n",
                "---\ntype: project\n---\n# Acme\n",
            ),
            (
                "---\ntype: \"\"\n---\n# Acme\n",
                "---\ntype: project\n---\n# Acme\n",
            ),
            (
                "---\ntype: ''\n---\n# Acme\n",
                "---\ntype: project\n---\n# Acme\n",
            ),
            (
                "---\ntype: ~\n---\n# Acme\n",
                "---\ntype: project\n---\n# Acme\n",
            ),
            (
                "---\nowner: me\ntype:\nstatus: active\n---\n# Acme\n",
                "---\nowner: me\ntype: project\nstatus: active\n---\n# Acme\n",
            ),
            (
                "---\r\ntype:\r\n---\r\n# Acme\r\n",
                "---\r\ntype: project\r\n---\r\n# Acme\r\n",
            ),
        ] {
            let notes = vec![note("Acme/index.md", before)];
            let set = set_of(&notes);
            let out = mark_project(&set, &vp("Acme")).unwrap();
            let [FileChange::Edit { path, edits }] = out.changes.as_slice() else {
                panic!("one edit expected: {:?}", out.changes);
            };
            assert_eq!(path, &vp("Acme/index.md"));
            // Only the `type:` line is rewritten: the edit spans whole lines (R-3.1.41).
            let starts: Vec<usize> = notes[0].lines().iter().map(|l| l.start).collect();
            assert!(
                edits.len() == 1
                    && starts.contains(&edits[0].range.start)
                    && starts.contains(&edits[0].range.end),
                "{before:?}: {edits:?}"
            );
            let text = crate::format::apply_edits(before, edits).unwrap();
            assert_eq!(text, after, "marking {before:?}");
            let marked = vec![note("Acme/index.md", &text)];
            assert!(
                set_of(&marked)
                    .projects()
                    .by_note(&vp("Acme/index.md"))
                    .is_some()
            );
        }
    }

    #[test]
    fn r_3_10_22_unmark_removes_the_type_line_and_keeps_the_rest() {
        // R-3.10.22: the `type: project` line goes (and a frontmatter left empty); the note,
        // its tasks and its other keys stay; the folder's tasks leave the project.
        let cases = [
            (
                "---\ntype: project\n---\n# Acme\n- [ ] Call\n",
                "# Acme\n- [ ] Call\n",
            ),
            (
                "---\nkey: acme\ntype: project\nstatus: active\n---\n# Acme\n",
                "---\nkey: acme\nstatus: active\n---\n# Acme\n",
            ),
            ("---\r\ntype: project\r\n---\r\n# Acme\r\n", "# Acme\r\n"),
        ];
        for (before, after) in cases {
            let notes = vec![
                note("Acme/index.md", before),
                note("Acme/a.md", "- [ ] x\n"),
            ];
            let set = set_of(&notes);
            assert!(set.projects().project_of(&notes[1], 0).is_some());
            let (path, text) = written(&unmark_project(&set, &vp("Acme")).unwrap(), before);
            assert_eq!(path.as_str(), "Acme/index.md");
            assert_eq!(text, after, "{before:?}");
            let gone = vec![note("Acme/index.md", &text), notes[1].clone()];
            let set = set_of(&gone);
            assert_eq!(set.projects().list, []);
            assert_eq!(set.projects().project_of(&gone[1], 0), None);
        }
        let notes = vec![note("plain/index.md", "# Plain\n")];
        assert_eq!(
            unmark_project(&set_of(&notes), &vp("plain")).unwrap_err(),
            OpError::NotAProject(vp("plain"))
        );
    }

    proptest! {
        // R-3.3.58: every non-blank one-line name gives a valid project path in the folder.
        #[test]
        fn every_name_gives_a_valid_path(name in "[^\\n\\r]{1,40}", nested in any::<bool>()) {
            prop_assume!(!name.trim().is_empty());
            let notes = Vec::new();
            let set = set_of(&notes);
            let folder = nested.then(|| vp("work"));
            match plan_project(&set, &name, None, folder.as_ref()) {
                Ok(p) => {
                    prop_assert!(p.path.is_markdown());
                    prop_assert_eq!(p.path.file_name(), "index.md");
                    prop_assert_eq!(p.path.as_str().starts_with("work/"), nested);
                    prop_assert_eq!(
                        p.path.as_str().matches('/').count(),
                        1 + usize::from(nested)
                    );
                    let (path, content) = written(&create_project(&set, &p).unwrap(), "");
                    let after = vec![ParsedNote::parse(path, content)];
                    let after = set_of(&after);
                    prop_assert_eq!(after.projects().list.len(), 1);
                }
                // A key made from the name is always valid; only a reserved name can refuse.
                Err(OpError::Path(_)) => {}
                Err(e) => prop_assert!(false, "{e}"),
            }
        }

        // R-3.10.22: marking then unmarking an existing index.md leaves it as it was, whatever
        // else its frontmatter holds (unknown keys, comments, lists) and whatever its body.
        #[test]
        fn r_3_10_22_mark_then_unmark_round_trips(
            fields in prop::collection::vec(
                prop::sample::select(vec![
                    "tags: [a, b]", "owner: \"Me\"", "# a comment", "key: k1",
                    "list:\n  - one\n  - two", "status: active", "title: Café",
                ]),
                0..4,
            ),
            frontmatter in any::<bool>(),
            body in "[a-z #\\-\\[\\]\\n]{0,40}",
            crlf in any::<bool>(),
        ) {
            let mut fm = String::new();
            if frontmatter {
                fm.push_str("---\n");
                for f in &fields {
                    fm.push_str(f);
                    fm.push('\n');
                }
                fm.push_str("---\n");
            }
            let mut before = format!("{fm}{body}");
            if crlf {
                before = before.replace('\n', "\r\n");
            }
            let notes = vec![note("Acme/index.md", &before)];
            let set = set_of(&notes);
            let marked = match mark_project(&set, &vp("Acme")) {
                Ok(out) => written(&out, &before).1,
                // A body that reads as a frontmatter or a heading-less YAML block may refuse.
                Err(OpError::Format(_) | OpError::OtherType { .. }) => return Ok(()),
                Err(e) => return Err(TestCaseError::fail(e.to_string())),
            };
            let marked_notes = vec![note("Acme/index.md", &marked)];
            let set = set_of(&marked_notes);
            prop_assert!(set.projects().by_note(&vp("Acme/index.md")).is_some());
            let unmarked = written(&unmark_project(&set, &vp("Acme")).unwrap(), &marked).1;
            // A frontmatter that held nothing else goes with the line (R-3.10.22).
            let expected = if frontmatter && fields.is_empty() {
                if crlf { body.replace('\n', "\r\n") } else { body.clone() }
            } else {
                before
            };
            prop_assert_eq!(unmarked, expected);
        }
    }
}
