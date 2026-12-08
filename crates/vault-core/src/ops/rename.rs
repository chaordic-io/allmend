// SPDX-License-Identifier: AGPL-3.0-or-later
//! Renames: project keys, notes and attachments (R-3.1.38, R-3.1.49, R-3.1.50, R-3.1.59).

use super::links::{encode_dest, relative_path, resolve_relative};
use super::resolve::FileTable;
use super::set::NoteSet;
use super::{Changes, OpError, OpOutcome, OpWarning};
use crate::format::{Edit, ParsedNote};
use crate::model::fold::eq_folded;
use crate::model::{KnownKey, Link, LinkKind, LinkSyntax};
use crate::paths::{VaultPath, without_md};
use crate::project::ProjectKey;

/// Writes a project's generated key into its note's frontmatter (R-3.1.38), so `@project(key)`
/// keeps working when titles change. A project whose key is already written is unchanged.
///
/// # Errors
/// [`OpError::UnknownProject`]; frontmatter that cannot be edited.
pub fn ensure_project_key(set: &NoteSet<'_>, key: &str) -> Result<OpOutcome, OpError> {
    let p = set
        .projects()
        .by_key(key)
        .ok_or_else(|| OpError::UnknownProject(key.to_owned()))?;
    let mut changes = Changes::default();
    if p.key_generated {
        write_key(set, p, key, &mut changes)?;
    }
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// Writes `key:` into a project's `index.md`. A project always has its `index.md`, the note
/// that marks its folder (R-3.1.36, R-3.1.43).
///
/// # Errors
/// [`OpError::NoSuchNote`] if it does not; frontmatter that cannot be edited.
fn write_key(
    set: &NoteSet<'_>,
    p: &crate::project::Project,
    key: &str,
    changes: &mut Changes,
) -> Result<(), OpError> {
    let note = set.note(&p.note)?;
    changes.edit(&p.note, note.set_frontmatter_field("key", key)?);
    Ok(())
}

/// Writes the generated key of every project that moving the files in `moves` (old path to new)
/// would give another key into its `index.md` first (R-3.10.16, R-3.1.38), so a rename or move
/// never changes which tasks belong to a project and `@project(key)` tokens keep resolving.
/// `folder` is the folder being renamed (old, new), when it is one. A project whose key is
/// written already, or that the move leaves keyed as it was, is unchanged.
///
/// # Errors
/// Frontmatter that cannot be edited.
pub fn keep_project_keys(
    set: &NoteSet<'_>,
    moves: &std::collections::BTreeMap<VaultPath, VaultPath>,
    folder: Option<(&VaultPath, &VaultPath)>,
) -> Result<OpOutcome, OpError> {
    use crate::project::{Project, Projects};
    let before = set.projects();
    // A project's index note keeps the project only as an `index.md`: renamed or moved to any
    // other name, its key, title and status would be lost and its tasks would leave it, so
    // that is refused; renaming its folder renames the project (R-3.10.16, R-3.1.36).
    let is_index = |p: &VaultPath| p.file_name().eq_ignore_ascii_case("index.md");
    for p in &before.list {
        if let Some(to) = moves.get(&p.note)
            && !is_index(to)
        {
            return Err(OpError::ProjectIndex {
                path: p.note.clone(),
                to: to.clone(),
                project: p.title.clone(),
                key: p.key.as_str().to_owned(),
            });
        }
    }
    // Where a project's folder is after the move.
    let moved_folder = |p: &Project| -> VaultPath {
        if let Some((from, to)) = folder
            && let Some(rest) = p.folder.as_str().strip_prefix(from.as_str())
            && (rest.is_empty() || rest.starts_with('/'))
            && let Ok(new) = VaultPath::new(&format!("{to}{rest}"))
        {
            return new;
        }
        match moves.get(&p.note) {
            Some(to) if is_index(to) => to.parent().unwrap_or_else(|| p.folder.clone()),
            _ => p.folder.clone(),
        }
    };
    let mut notes: Vec<crate::model::Note> = set
        .notes()
        .iter()
        .map(|n| {
            let mut note = n.note();
            if let Some(to) = moves.get(&n.path) {
                note.path = to.clone();
            }
            note
        })
        .collect();
    let mut kept: Vec<&Project> = Vec::new();
    // Each written key is taken first and may free or take another's generated key, so the
    // projects are resolved again until no key changes.
    loop {
        notes.sort_by(|a, b| a.path.cmp(&b.path));
        let (after, _) = Projects::resolve(&notes);
        let changed: Vec<&Project> = before
            .list
            .iter()
            .filter(|p| p.key_generated && !kept.iter().any(|k| k.note == p.note))
            .filter(|p| {
                let at = moved_folder(p);
                after
                    .list
                    .iter()
                    .find(|a| a.folder == at)
                    .is_some_and(|a| a.key != p.key)
            })
            .collect();
        if changed.is_empty() {
            break;
        }
        for p in changed {
            let at = moves
                .get(&p.note)
                .cloned()
                .unwrap_or_else(|| p.note.clone());
            if let Some(n) = notes.iter_mut().find(|n| n.path == at) {
                n.key = Some(p.key.as_str().to_owned());
            } else if let Ok(index) = moved_folder(p).join("index.md") {
                let text = format!("---\nkey: {}\n---\n# {}\n", p.key, p.title);
                notes.push(ParsedNote::parse(index, text).note());
            }
            kept.push(p);
        }
    }
    let mut changes = Changes::default();
    for p in kept {
        write_key(set, p, p.key.as_str(), &mut changes)?;
    }
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// Renames a project key (R-3.1.50): the project note's `key:` and every `@project(old)` in the
/// vault (value compared after trimming) become `new`. Nothing else changes.
///
/// # Errors
/// [`OpError::UnknownProject`], [`OpError::InvalidKey`], [`OpError::KeyTaken`].
pub fn rename_project_key(set: &NoteSet<'_>, old: &str, new: &str) -> Result<OpOutcome, OpError> {
    let p = set
        .projects()
        .by_key(old)
        .ok_or_else(|| OpError::UnknownProject(old.to_owned()))?;
    let new_key = ProjectKey::new(new).map_err(|_| OpError::InvalidKey(new.to_owned()))?;
    if new != old && set.projects().by_key(new).is_some() {
        return Err(OpError::KeyTaken(new.to_owned()));
    }
    let mut changes = Changes::default();
    if new == old {
        return Ok(OpOutcome::default());
    }
    write_key(set, p, new_key.as_str(), &mut changes)?;
    for n in set.notes() {
        for t in &n.tasks {
            for k in t.tokens_with(KnownKey::Project.as_str()) {
                if k.value.as_deref().map(str::trim) == Some(old) {
                    changes.edit(&n.path, Edit::replace(k.span, format!("@project({new})")));
                }
            }
        }
    }
    Ok(OpOutcome {
        changes: changes.into_vec(),
        ..OpOutcome::default()
    })
}

/// A wiki link's text split around its target: the opening (`[[` or `![[`), the target as
/// written (trimmed), and the heading part with the closing brackets.
struct WikiParts<'s> {
    open: &'s str,
    target: &'s str,
    rest: &'s str,
}

impl<'s> WikiParts<'s> {
    fn of(src: &'s str, link: &Link) -> Self {
        let s = &src[link.span.range()];
        let open = if s.starts_with("![[") { 3 } else { 2 };
        let inner = &s[open..s.len() - 2];
        // A link's text after `|` (R-3.1.23) stays as written, with the heading part.
        let main = inner.find('|').map_or(inner, |i| &inner[..i]);
        let (target, rest) = match main.find('#') {
            Some(i) => (&inner[..i], &inner[i..]),
            None => (main, &inner[main.len()..]),
        };
        Self {
            open: &s[..open],
            target: target.trim(),
            rest,
        }
    }

    /// The `.md` suffix as written, or `""`.
    fn ext(&self) -> &'s str {
        &self.target[without_md(self.target).len()..]
    }

    fn with_target(&self, target: &str) -> String {
        format!("{}{target}{}]]", self.open, self.rest)
    }
}

/// The new target of a wiki link that points at `old` by path or by file name, or `None` if it
/// points by title (which a rename does not change): the new path or name (a name another note
/// shares becomes a path), keeping a written `.md` suffix.
fn renamed_target(
    set: &NoteSet<'_>,
    parts: &WikiParts<'_>,
    old: &VaultPath,
    new: &VaultPath,
) -> Option<String> {
    let bare = without_md(parts.target);
    let by_path = eq_folded(bare, without_md(old.as_str()));
    let by_name = !bare.contains('/') && eq_folded(bare, old.file_stem());
    if !by_path && !by_name {
        return None;
    }
    let name_clash = set
        .notes()
        .iter()
        .any(|n| &n.path != old && eq_folded(n.path.file_stem(), new.file_stem()));
    let new_target = if by_path || name_clash {
        without_md(new.as_str())
    } else {
        new.file_stem()
    };
    Some(format!("{new_target}{}", parts.ext()))
}

/// The rewritten markdown link with destination `dest`, or `None` when its form cannot be
/// rewritten safely (a reference link, a destination with a title).
fn markdown_rewrite(src: &str, link: &Link, dest: &str) -> Option<String> {
    let s = &src[link.span.range()];
    let open = s.rfind("](")?;
    if !s.ends_with(')') {
        return None;
    }
    let raw = &s[open + 2..s.len() - 1];
    let trimmed = raw.trim();
    let angle = trimmed.starts_with('<') && trimmed.ends_with('>');
    if !angle && (trimmed.contains(char::is_whitespace) || trimmed.contains(['"', '\''])) {
        return None;
    }
    let fragment = trimmed.trim_start_matches('<').trim_end_matches('>');
    let fragment = fragment.find('#').map_or("", |i| &fragment[i..]);
    let new_dest = if angle {
        format!("<{dest}{fragment}>")
    } else {
        format!("{}{fragment}", encode_dest(dest))
    };
    Some(format!("{}{new_dest})", &s[..open + 2]))
}

fn line_of(note: &ParsedNote, offset: usize) -> u32 {
    let n = note.lines().partition_point(|l| l.end <= offset);
    u32::try_from(n + 1).unwrap_or(u32::MAX)
}

/// The wiki link rewritten so that after the rename it still points at `want` (the renamed
/// note at its new path, or the note it pointed at before): a link to `old` by path or name
/// gets the new path or name; then, if the link would resolve elsewhere after the rename (the
/// new name or path captures it from another note, or a link by title loses the renamed
/// note to another note with that title), it gets `want`'s path. `None` when it stays as is.
fn wiki_keeping_target(
    set: &NoteSet<'_>,
    after: &NoteSet<'_>,
    src: &str,
    link: &Link,
    renamed: Option<(&VaultPath, &VaultPath)>,
    want: &VaultPath,
) -> Option<String> {
    let parts = WikiParts::of(src, link);
    let target = renamed
        .and_then(|(old, new)| renamed_target(set, &parts, old, new))
        .unwrap_or_else(|| parts.target.to_owned());
    let target = if after.resolve_wiki(&target).map(|n| &n.path) == Some(want) {
        target
    } else {
        format!("{}{}", without_md(want.as_str()), parts.ext())
    };
    (target != parts.target).then(|| parts.with_target(&target))
}

/// The link edits and warnings a rename gathers.
#[derive(Default)]
struct Rewrites {
    changes: Changes,
    warnings: Vec<OpWarning>,
}

impl Rewrites {
    /// The markdown link rewritten to point at `dest` relative to `base`, or `None` (with a
    /// warning) when its form cannot be rewritten safely.
    fn markdown(
        &mut self,
        n: &ParsedNote,
        link: &Link,
        base: Option<&VaultPath>,
        dest: &str,
    ) -> Option<String> {
        let rel = relative_path(base, dest);
        let r = markdown_rewrite(n.source(), link, &rel);
        if r.is_none() {
            self.warnings.push(OpWarning::LinkNotRewritten {
                path: n.path.clone(),
                line: line_of(n, link.span.start),
            });
        }
        r
    }

    /// The wiki link in `n` to the file `before` rewritten so that it names `want` in the vault
    /// `after` gives (its notes, its files, and the path `n` will have): a link by path gets
    /// `want`'s path, one by file name `want`'s file name, each only if it reads back as a link
    /// to `want`, else `want`'s full path. If neither does (a name with `#`, `[` or `]`), the
    /// link is reported (R-3.1.59).
    fn file_wiki(
        &mut self,
        n: &ParsedNote,
        link: &Link,
        after: (&NoteSet<'_>, &FileTable, &VaultPath),
        before: &VaultPath,
        want: &VaultPath,
    ) -> Option<String> {
        let (notes, files, at) = after;
        let parts = WikiParts::of(n.source(), link);
        let candidate = if want == before {
            parts.target.to_owned()
        } else if eq_folded(parts.target, before.as_str()) {
            want.as_str().to_owned()
        } else {
            want.file_name().to_owned()
        };
        let target = [candidate, want.as_str().to_owned()]
            .into_iter()
            .find(|t| reads_back(notes, files, at, link, &parts.with_target(t), want));
        if target.is_none() {
            self.warnings.push(OpWarning::LinkNotRewritten {
                path: n.path.clone(),
                line: line_of(n, link.span.start),
            });
        }
        target
            .filter(|t| t != parts.target)
            .map(|t| parts.with_target(&t))
    }

    /// Points every run's `@procedure` in `n` that names a moved procedure at its new path
    /// (R-3.1.78): `moved` gives a note's new path, or `None` when it stays. A path that cannot
    /// be a token's value is reported, not written.
    fn procedure_tokens(
        &mut self,
        set: &NoteSet<'_>,
        n: &ParsedNote,
        moved: &dyn Fn(&VaultPath) -> Option<VaultPath>,
    ) {
        for t in &n.tasks {
            for tok in t.tokens_with(crate::format::procedure::RUN_KEY) {
                let Some(value) = tok.value.as_deref() else {
                    continue;
                };
                let Some(to) = set.resolve_wiki(value.trim()).and_then(|p| moved(&p.path)) else {
                    continue;
                };
                if crate::format::token_value_writable(to.as_str()) {
                    self.changes.edit(
                        &n.path,
                        Edit::replace(
                            tok.span,
                            format!("@{}({to})", crate::format::procedure::RUN_KEY),
                        ),
                    );
                } else {
                    self.warnings.push(OpWarning::LinkNotRewritten {
                        path: n.path.clone(),
                        line: line_of(n, tok.span.start),
                    });
                }
            }
        }
    }

    /// Records `replacement` for `link` when it differs from the link's text.
    fn apply(&mut self, n: &ParsedNote, link: &Link, replacement: Option<String>) {
        if let Some(r) = replacement
            && r != n.source()[link.span.range()]
        {
            self.changes.edit(&n.path, Edit::replace(link.span, r));
        }
    }

    fn finish(self) -> OpOutcome {
        OpOutcome {
            changes: self.changes.into_vec(),
            warnings: self.warnings,
            ..OpOutcome::default()
        }
    }
}

/// Points every link to the note `old` at the note `new`, which exists, before `old` is deleted
/// (R-3.3.125, consolidating notes): each wiki link that resolves to `old` gets `new`'s file
/// name, or its path when another note shares the name or the name would resolve elsewhere once
/// `old` is gone, keeping a written
/// `.md` suffix, the `!`, the heading part and the link's text as written; a markdown link gets
/// `new`'s path relative to its note; a run's `@procedure` naming `old` names `new`. The links
/// in `old` itself are left (it is about to go). A link whose form cannot be rewritten (a
/// reference-style link, a destination with a title, a name holding `#`, `[` or `]`) is
/// reported in the warnings. Deleting `old` is the caller's job.
///
/// # Errors
/// [`OpError::NoSuchNote`] for `old` or `new`.
pub fn redirect_note_links(
    set: &NoteSet<'_>,
    old: &VaultPath,
    new: &VaultPath,
) -> Result<OpOutcome, OpError> {
    set.note(old)?;
    set.note(new)?;
    // The vault as it will be once `old` is deleted, to check what each link resolves to then.
    let after = NoteSet::from_refs(
        set.notes().iter().copied().filter(|n| &n.path != old),
        set.inbox().clone(),
    );
    // A wiki link gets the file name only when no other note shares it, as a rename does.
    let shared = after
        .notes()
        .iter()
        .any(|o| &o.path != new && eq_folded(o.path.file_stem(), new.file_stem()));
    let mut out = Rewrites::default();
    for n in set.notes().iter().filter(|n| &n.path != old) {
        let src = n.source();
        for link in &n.links {
            if matches!(link.kind, LinkKind::Task | LinkKind::External) || link.target.is_empty() {
                continue;
            }
            if set
                .resolve_link(&n.path, link)
                .is_none_or(|t| &t.path != old)
            {
                continue;
            }
            let replacement = match link.syntax {
                LinkSyntax::Wiki => {
                    let parts = WikiParts::of(src, link);
                    let ext = parts.ext();
                    let by_name = (!shared).then(|| format!("{}{ext}", new.file_stem()));
                    let target = by_name
                        .into_iter()
                        .chain([format!("{}{ext}", without_md(new.as_str()))])
                        .find(|t| {
                        let text = parts.with_target(t);
                        let parsed = ParsedNote::parse(n.path.clone(), text.clone());
                        matches!(parsed.links.as_slice(), [l] if l.span.range() == (0..text.len())
                            && l.heading == link.heading
                            && after.resolve_link(&n.path, l).is_some_and(|t| &t.path == new))
                    });
                    if target.is_none() {
                        out.warnings.push(OpWarning::LinkNotRewritten {
                            path: n.path.clone(),
                            line: line_of(n, link.span.start),
                        });
                    }
                    target.map(|t| parts.with_target(&t))
                }
                LinkSyntax::Markdown => {
                    out.markdown(n, link, n.path.parent().as_ref(), new.as_str())
                }
            };
            out.apply(n, link, replacement);
        }
        out.procedure_tokens(set, n, &|p| (p == old).then(|| new.clone()));
    }
    Ok(out.finish())
}

/// Rewrites the links affected by renaming the note `old` to `new` (R-3.1.49): every wiki link
/// that points at `old` by path or by file name gets the new path or name (keeping a `.md`
/// suffix, the heading part and the embed `!`; a file name that another note shares becomes a
/// path); links by title are unchanged. A wiki link that would resolve to another note after the
/// rename (one the new name or path captures, or one by title that another note with that title
/// would take) gets the path of the note it pointed at, so every link keeps its target
/// (docs/decisions/2026-11-27-a-rename-keeps-every-link-pointing-at-its-note.md). Markdown links
/// to `old` get the new relative path; if the folder changes, the renamed note's own relative
/// markdown links are recomputed from its new folder. Reference-style links and destinations with a title are reported, not rewritten.
/// Moving the file itself is the caller's job.
///
/// # Errors
/// [`OpError::NoSuchNote`] for `old`; [`OpError::Exists`] if another note has `new`'s path
/// (ignoring letter case); [`OpError::NotANote`] if `new` is not a note path.
pub fn rename_note_links(
    set: &NoteSet<'_>,
    old: &VaultPath,
    new: &VaultPath,
) -> Result<OpOutcome, OpError> {
    set.note(old)?;
    super::create::require_note_path(new)?;
    if set
        .notes()
        .iter()
        .any(|n| &n.path != old && n.path.case_key() == new.case_key())
    {
        return Err(OpError::Exists(new.clone()));
    }
    let moved_folder = old.parent() != new.parent();
    // The vault as it will be after the rename, to check what each rewritten wiki link resolves
    // to then.
    let renamed = ParsedNote::parse(new.clone(), set.note(old)?.source());
    let after = NoteSet::from_refs(
        set.notes()
            .iter()
            .copied()
            .filter(|n| &n.path != old)
            .chain(std::iter::once(&renamed)),
        set.inbox().clone(),
    );
    let mut out = Rewrites::default();
    for n in set.notes() {
        let src = n.source();
        let is_self = &n.path == old;
        let base = if is_self {
            new.parent()
        } else {
            n.path.parent()
        };
        for link in &n.links {
            if matches!(link.kind, LinkKind::Task | LinkKind::External) || link.target.is_empty() {
                continue;
            }
            let before = set.resolve_link(&n.path, link);
            let points_here = before.is_some_and(|t| &t.path == old);
            let replacement = match link.syntax {
                LinkSyntax::Wiki => before.and_then(|b| {
                    let want = if points_here { new } else { &b.path };
                    let renamed = points_here.then_some((old, new));
                    wiki_keeping_target(set, &after, src, link, renamed, want)
                }),
                LinkSyntax::Markdown => {
                    let dest = if points_here {
                        Some(new.as_str().to_owned())
                    } else if is_self && moved_folder {
                        resolve_relative(old.parent().as_ref(), &link.target)
                    } else {
                        None
                    };
                    dest.and_then(|dest| out.markdown(n, link, base.as_ref(), &dest))
                }
            };
            out.apply(n, link, replacement);
        }
        out.procedure_tokens(set, n, &|p| (p == old).then(|| new.clone()));
    }
    Ok(out.finish())
}

/// The file a link in the note `from` names in a vault of `set`'s notes and `files`, or `None`
/// when it names a note (a note wins, R-3.1.59) or nothing.
fn file_of(
    set: &NoteSet<'_>,
    files: &FileTable,
    from: &VaultPath,
    link: &Link,
) -> Option<VaultPath> {
    if set.resolve_link(from, link).is_some() {
        return None;
    }
    files.resolve(from, link)
}

/// Whether `text`, written in place of `link` in the note `from`, reads back as one link like
/// `link` (same kind of link, same heading part) that names the file `want` in a vault of
/// `set`'s notes and `files`. A name holding `#`, `[` or `]` does not (R-3.1.59).
fn reads_back(
    set: &NoteSet<'_>,
    files: &FileTable,
    from: &VaultPath,
    link: &Link,
    text: &str,
    want: &VaultPath,
) -> bool {
    let parsed = ParsedNote::parse(from.clone(), text.to_owned());
    match parsed.links.as_slice() {
        [l] if l.span.range() == (0..text.len())
            && l.syntax == link.syntax
            && l.heading == link.heading =>
        {
            file_of(set, files, from, l).as_ref() == Some(want)
        }
        _ => false,
    }
}

/// Rewrites the links affected by renaming the file `old` (not a note) to `new` (R-3.1.59), as
/// a note rename does (R-3.1.49): every link that resolves to `old` keeps pointing at it. A wiki
/// link by path gets the new path; one by file name the new file name, or the new path when that
/// name would resolve elsewhere; the `!`, the heading part and the link text stay. A markdown
/// link gets the new path relative to its note, percent-encoded (reference-style links and
/// destinations with a title are reported, not rewritten). A wiki link to another file that the
/// new name would capture gets that file's path. Moving the file itself is the caller's job.
///
/// # Errors
/// [`OpError::NoSuchFile`] for `old`; [`OpError::NotAnAttachment`] if `old` or `new` is a note
/// or under `.allmend/`; [`OpError::Exists`] if a file or note has `new`'s path (ignoring case).
pub fn rename_file_links(
    set: &NoteSet<'_>,
    files: &FileTable,
    old: &VaultPath,
    new: &VaultPath,
) -> Result<OpOutcome, OpError> {
    for p in [old, new] {
        if !crate::paths::is_attachment(p) {
            return Err(OpError::NotAnAttachment(p.clone()));
        }
    }
    if !files.contains(old) {
        return Err(OpError::NoSuchFile(old.clone()));
    }
    let taken = files
        .paths()
        .chain(set.notes().iter().map(|n| &n.path))
        .any(|p| p != old && p.case_key() == new.case_key());
    if taken {
        return Err(OpError::Exists(new.clone()));
    }
    let mut after = files.clone();
    after.remove(old);
    after.insert(new.clone());
    let mut out = Rewrites::default();
    for n in set.notes() {
        for link in &n.links {
            let Some(before) = file_of(set, files, &n.path, link) else {
                continue;
            };
            let want = if &before == old { new } else { &before };
            let replacement = match link.syntax {
                LinkSyntax::Wiki => out.file_wiki(n, link, (set, &after, &n.path), &before, want),
                LinkSyntax::Markdown if &before == old => {
                    out.markdown(n, link, n.path.parent().as_ref(), new.as_str())
                }
                LinkSyntax::Markdown => None,
            };
            out.apply(n, link, replacement);
        }
        out.procedure_tokens(set, n, &|p| (p == old).then(|| new.clone()));
    }
    Ok(out.finish())
}

/// Rewrites the links affected by moving several notes and files at once (a folder rename,
/// R-3.10.16), in one pass over the vault: `moves` maps each moved path to its new path. Every
/// link keeps pointing at what it pointed at, as [`rename_note_links`] (R-3.1.49) and
/// [`rename_file_links`] (R-3.1.59) keep it for one note or file, and a moved note's relative
/// markdown links are recomputed from its new folder. Moving the files is the caller's job;
/// checking that the new paths are free is too.
#[must_use]
pub fn move_links(
    set: &NoteSet<'_>,
    files: &FileTable,
    moves: &std::collections::BTreeMap<VaultPath, VaultPath>,
) -> OpOutcome {
    let new_path = |p: &VaultPath| moves.get(p).unwrap_or(p).clone();
    let renamed: Vec<ParsedNote> = set
        .notes()
        .iter()
        .filter_map(|n| {
            moves
                .get(&n.path)
                .map(|to| ParsedNote::parse(to.clone(), n.source()))
        })
        .collect();
    let after = NoteSet::from_refs(
        set.notes()
            .iter()
            .copied()
            .filter(|n| !moves.contains_key(&n.path))
            .chain(renamed.iter()),
        set.inbox().clone(),
    );
    let mut after_files = files.clone();
    for (from, to) in moves {
        if files.contains(from) {
            after_files.remove(from);
            after_files.insert(to.clone());
        }
    }
    let mut out = Rewrites::default();
    for n in set.notes() {
        let at = new_path(&n.path);
        let base = at.parent();
        let moved_folder = base != n.path.parent();
        for link in &n.links {
            if matches!(link.kind, LinkKind::Task | LinkKind::External) || link.target.is_empty() {
                continue;
            }
            let note = set.resolve_link(&n.path, link).map(|b| &b.path);
            let file = || files.resolve(&n.path, link);
            let replacement = match (link.syntax, note) {
                (LinkSyntax::Wiki, Some(b)) => {
                    let want = new_path(b);
                    let renamed = (&want != b).then_some((b, &want));
                    wiki_keeping_target(set, &after, n.source(), link, renamed, &want)
                }
                (LinkSyntax::Wiki, None) => file().and_then(|f| {
                    out.file_wiki(n, link, (&after, &after_files, &at), &f, &new_path(&f))
                }),
                (LinkSyntax::Markdown, _) => {
                    let before = note.cloned().or_else(file);
                    let dest = match before {
                        Some(b) if moves.contains_key(&b) => Some(new_path(&b).as_str().to_owned()),
                        _ if moved_folder => {
                            resolve_relative(n.path.parent().as_ref(), &link.target)
                        }
                        _ => None,
                    };
                    dest.and_then(|dest| out.markdown(n, link, base.as_ref(), &dest))
                }
            };
            out.apply(n, link, replacement);
        }
        out.procedure_tokens(set, n, &|p| moves.get(p).cloned());
    }
    out.finish()
}
