// SPDX-License-Identifier: AGPL-3.0-or-later
//! Attachments (R-3.10.10 to R-3.10.12, R-3.1.59): files that are not notes, added into the
//! vault's attachments folder, read back as bytes, and listed with the notes linking to them.
//! Links resolve to them by the one resolver ([`FileTable`]), after the notes.

use std::collections::{BTreeMap, BTreeSet};

use super::api::{AddedAttachment, AttachmentInfo, FileInfo, NoteSummary};
use super::{ApiError, Session};
use crate::format::ParsedNote;
use crate::history::Actor;
use crate::index::{LinkRef, LinkTarget};
use crate::model::{Link, LinkKind};
use crate::ops::FileTable;
use crate::paths::{VaultPath, is_attachment, numbered_path, plain_file_name, portable_file_name};
use crate::vault::{NewContent, WriteOutcome};

/// The most an added file may be, in bytes (32 MiB, R-3.10.10): the sync server's default
/// per-file limit (`sync.max_blob_bytes`), so a file the app takes in always syncs.
pub const MAX_ATTACHMENT_BYTES: usize = 32 * 1024 * 1024;

/// How many numbered names an add tries before it gives up.
const MAX_TRIES: u32 = 10_000;

/// The link text an add returns (R-3.1.59): an embed of the full path.
#[must_use]
pub fn embed_link(path: &VaultPath) -> String {
    format!("![[{path}]]")
}

/// Whether a file named `name` would be a note (R-3.10.10): its name ends in `.md`, in any
/// letter case.
pub(super) fn is_note_name(name: &str) -> bool {
    name.len() >= 3
        && name
            .get(name.len() - 3..)
            .is_some_and(|end| end.eq_ignore_ascii_case(".md"))
}

/// Whether the parse reads [`embed_link`] of `path` as one link naming exactly `path`.
fn link_names(path: &VaultPath) -> bool {
    let Ok(note) = VaultPath::new("n.md") else {
        return false;
    };
    let parsed = ParsedNote::parse(note, embed_link(path));
    matches!(parsed.links.as_slice(), [l] if l.target == path.as_str() && l.heading.is_none())
}

/// The name an added file gets in `folder` (R-3.1.59): its own name made portable, or, when
/// the link to that would not name it (emphasis markers in the name), the plain form, or, should
/// even that fail, [`crate::paths::FALLBACK_NAME`] with the name's extension.
#[must_use]
pub fn attachment_name(folder: &VaultPath, file_name: &str) -> String {
    file_name_in(Some(folder), file_name)
}

/// [`attachment_name`] for any folder, `None` being the vault's root: the name a file added to
/// a folder (R-3.10.26) or renamed (R-3.10.25) gets.
#[must_use]
pub(crate) fn file_name_in(folder: Option<&VaultPath>, file_name: &str) -> String {
    let names = |p: &str| super::files::in_folder(folder, p).is_ok_and(|p| link_names(&p));
    let name = portable_file_name(file_name);
    if names(&name) {
        return name;
    }
    let plain = plain_file_name(file_name);
    if names(&plain) {
        return plain;
    }
    let ext = plain
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map_or(String::new(), |(_, e)| format!(".{e}"));
    format!("{}{ext}", crate::paths::FALLBACK_NAME)
}

/// The folder a file attached to `note` goes into (R-3.1.59): the note's own folder path inside
/// the attachments folder `attachments` (`Work/Clients/Acme.md` into
/// `attachments/Work/Clients`), the attachments folder itself for a note at the root, and the
/// note's own folder for a note already inside the attachments folder.
#[must_use]
pub fn attachment_folder(attachments: &VaultPath, note: &VaultPath) -> VaultPath {
    let Some(folder) = note.parent() else {
        return attachments.clone();
    };
    let inside = folder.case_key() == attachments.case_key()
        || folder
            .case_key()
            .strip_prefix(&attachments.case_key())
            .is_some_and(|rest| rest.starts_with('/'));
    if inside {
        return folder;
    }
    // Both are portable paths, so joining them is one too; the attachments folder is kept should
    // that ever fail.
    attachments
        .join(folder.as_str())
        .unwrap_or_else(|_| attachments.clone())
}

impl Session {
    /// The files that are not notes, as last read.
    #[must_use]
    pub fn files(&self) -> &FileTable {
        &self.files
    }

    /// Re-reads which of `paths` exist as files that are not notes; returns those that
    /// appeared or went.
    pub(crate) fn reread_files(&mut self, paths: &[VaultPath]) -> Vec<VaultPath> {
        let mut changed = Vec::new();
        for path in paths.iter().filter(|p| is_attachment(p)) {
            let had = self.files.contains(path);
            match self.vault.fs().exists(path) {
                Ok(true) => self.files.insert(path.clone()),
                Ok(false) => self.files.remove(path),
                // A storage hiccup is not a deletion (R-3.10.1): the table keeps what it had.
                Err(_) => {}
            }
            if self.files.contains(path) != had {
                changed.push(path.clone());
            }
        }
        changed
    }

    /// Takes the files that are not notes from a full listing.
    pub(crate) fn set_files(&mut self, listed: &[VaultPath]) {
        self.files = FileTable::new(listed.iter().filter(|p| is_attachment(p)));
    }

    /// The file a link in the note `from` names, when it names no note (R-3.1.59).
    pub(crate) fn file_of(&self, from: &VaultPath, link: &Link) -> Option<VaultPath> {
        let as_ref = LinkRef {
            kind: link.kind,
            syntax: link.syntax,
            target: link.target.clone(),
        };
        if self.index.resolve_link(from, &as_ref).is_some() {
            return None;
        }
        self.files.resolve(from, link)
    }

    /// [`Session::resolve_link`]'s fallback to files.
    pub(crate) fn resolve_file_link(&self, from: &VaultPath, link: &LinkRef) -> Option<LinkTarget> {
        if link.kind == LinkKind::Task {
            return None;
        }
        self.files
            .resolve_parts(from, link.kind, link.syntax, &link.target)
            .map(LinkTarget::File)
    }

    /// Adds a file to the vault's attachments folder as `actor` (R-3.10.10, R-3.1.59), at the
    /// note's folder path inside it ([`attachment_folder`]): under its own name made portable,
    /// with ` 2`, ` 3`, … before the extension when that name is taken (letter case ignored); a
    /// file under that folder with the same bytes is reused instead. The note is not changed:
    /// the caller inserts the returned link through its own write.
    ///
    /// # Errors
    /// `invalid` when `note` is not a note path, (field `file_name`) when the file's name ends
    /// in `.md` in any letter case, since an attachment is never a note, or (field `bytes`) when
    /// the file is larger than [`MAX_ATTACHMENT_BYTES`]; storage errors. Nothing is written
    /// then. Where storage folds case and the attachments folder is another spelling of one
    /// holding files, the file goes into that folder as it is spelt (R-3.10.16).
    pub fn add_attachment(
        &mut self,
        note: &VaultPath,
        file_name: &str,
        bytes: &[u8],
        actor: &Actor,
    ) -> Result<AddedAttachment, ApiError> {
        if !note.is_markdown() {
            return Err(ApiError::invalid(format!("`{note}` is not a note")));
        }
        let derived = attachment_folder(&self.vault.config().attachments, note);
        let name = attachment_name(&derived, file_name);
        if is_note_name(file_name) || is_note_name(&name) {
            return Err(ApiError::invalid(format!(
                "`{file_name}` is a note: notes are added as notes, not as attachments"
            ))
            .with_field("file_name"));
        }
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(ApiError::invalid(format!(
                "the file is {} bytes; an attachment can be at most 32 MiB ({MAX_ATTACHMENT_BYTES} bytes)",
                bytes.len()
            ))
            .with_field("bytes"));
        }
        // The core derives this folder, so it is never refused for its spelling: where storage
        // folds case and a known file is in another spelling of it (the note's folder renamed
        // only in case leaves its attachments where they are, R-3.1.59), the file goes into
        // that folder as the disk spells it, and the session tracks that path (R-3.10.16).
        let known: Vec<&VaultPath> = self.notes.keys().chain(self.files.paths()).collect();
        let folder = self.vault.folder_as_spelt(&derived, &known)?;
        if let Some(path) = self.same_bytes_in(&folder, bytes)? {
            return Ok(AddedAttachment {
                link: embed_link(&path),
                path,
            });
        }
        let taken: BTreeSet<String> = self
            .files
            .paths()
            .chain(self.notes.keys())
            .map(VaultPath::case_key)
            .collect();
        for n in 1..=MAX_TRIES {
            let path =
                numbered_path(&folder, &name, n).map_err(|e| ApiError::invalid(e.to_string()))?;
            if taken.contains(&path.case_key()) {
                continue;
            }
            match self
                .vault
                .write(&path, None, &NewContent::Bytes(bytes.to_vec()), actor)?
            {
                WriteOutcome::Written(_) | WriteOutcome::Unchanged { .. } => {
                    self.files.insert(path.clone());
                    return Ok(AddedAttachment {
                        link: embed_link(&path),
                        path,
                    });
                }
                // Another writer took the name meanwhile: try the next one.
                WriteOutcome::Conflict { .. } => {}
            }
        }
        Err(ApiError::conflict(format!(
            "every name for `{name}` in `{folder}` up to {MAX_TRIES} is taken"
        )))
    }

    /// Adds a file ([`Session::add_attachment`]) and appends its link to `note` as a line of
    /// its own, under `heading` when given (R-3.1.57: a missing note or heading is created), as
    /// `actor`: what the CLI's `allmend attach` and MCP's `add_attachment` do (R-3.3.49, R-3.3.68).
    /// A note path that cannot be written is refused before the file is added.
    ///
    /// # Errors
    /// As [`Session::add_attachment`] and the append.
    pub fn attach_to_note(
        &mut self,
        note: &VaultPath,
        file_name: &str,
        bytes: &[u8],
        heading: Option<&str>,
        actor: &Actor,
    ) -> Result<(AddedAttachment, super::Applied), ApiError> {
        crate::ops::require_note_path(note)?;
        let added = self.add_attachment(note, file_name, bytes, actor)?;
        let applied = self.run_op(actor, None, &|set, _| {
            crate::ops::append_to_note(set, note, &added.link, heading)
        })?;
        Ok((added, applied))
    }

    /// A file under `folder` whose bytes are exactly `bytes`, the first in path order.
    fn same_bytes_in(
        &self,
        folder: &VaultPath,
        bytes: &[u8],
    ) -> Result<Option<VaultPath>, ApiError> {
        let prefix = format!("{}/", folder.case_key());
        let len = bytes.len() as u64;
        for path in self.files.paths() {
            if !path.case_key().starts_with(&prefix) {
                continue;
            }
            // A size that differs rules the file out without reading it.
            if self.vault.fs().len(path)? != Some(len) {
                continue;
            }
            if self.vault.read_bytes(path)?.as_deref() == Some(bytes) {
                return Ok(Some(path.clone()));
            }
        }
        Ok(None)
    }

    /// The bytes of a vault file that is not a note (R-3.10.11).
    ///
    /// # Errors
    /// `invalid` for a note or a path under `.allmend/`; `notFound`; storage errors.
    pub fn read_file(&self, path: &VaultPath) -> Result<Vec<u8>, ApiError> {
        if !is_attachment(path) {
            return Err(ApiError::invalid(format!(
                "`{path}` is a note or under `{}/`; only other files are read as bytes",
                crate::paths::VAULT_DIR
            )));
        }
        self.vault
            .read_bytes(path)?
            .ok_or_else(|| ApiError::not_found(format!("no file `{path}`")))
    }

    /// The files in the vault that are not notes (outside `.allmend/`), in path order, each with
    /// its size and the notes linking to it (R-3.10.11); with `note`, only the files that note
    /// links to.
    ///
    /// # Errors
    /// `notFound` for a `note` the vault does not have; storage errors.
    pub fn list_attachments(
        &self,
        note: Option<&VaultPath>,
    ) -> Result<Vec<AttachmentInfo>, ApiError> {
        let mut linked: BTreeMap<VaultPath, BTreeSet<VaultPath>> = BTreeMap::new();
        for n in self.notes.values() {
            for l in &n.links {
                if let Some(f) = self.file_of(&n.path, l) {
                    linked.entry(f).or_default().insert(n.path.clone());
                }
            }
        }
        let only: Option<BTreeSet<VaultPath>> = match note {
            None => None,
            Some(p) => {
                let n = self
                    .notes
                    .get(p)
                    .ok_or_else(|| ApiError::not_found(format!("no note `{p}`")))?;
                Some(n.links.iter().filter_map(|l| self.file_of(p, l)).collect())
            }
        };
        let mut out = Vec::new();
        for path in self.files.paths() {
            if only.as_ref().is_some_and(|o| !o.contains(path)) {
                continue;
            }
            // Gone since it was listed: left out.
            let Some(size) = self.vault.fs().len(path)? else {
                continue;
            };
            out.push(AttachmentInfo {
                path: path.clone(),
                size,
                linked_from: linked
                    .get(path)
                    .map_or_else(Vec::new, |s| s.iter().cloned().collect()),
            });
        }
        Ok(out)
    }

    /// One file that is not a note (R-3.6.63): its size and the notes with a link resolving to
    /// it, by title, as [`Session::list_attachments`] gives them for every file, from one
    /// storage call for this file alone.
    ///
    /// # Errors
    /// `notFound` for a path the vault has no such file at (a note, a hidden file, gone);
    /// storage errors.
    pub fn file_info(&self, path: &VaultPath) -> Result<FileInfo, ApiError> {
        let missing = || ApiError::not_found(format!("no file `{path}`"));
        if !self.files.contains(path) {
            return Err(missing());
        }
        let size = self.vault.fs().len(path)?.ok_or_else(missing)?;
        let linked_from = self
            .notes
            .values()
            .filter(|n| {
                n.links
                    .iter()
                    .any(|l| self.file_of(&n.path, l).as_ref() == Some(path))
            })
            .map(|n| NoteSummary {
                vault: self.id.clone(),
                path: n.path.clone(),
                title: n.title.clone(),
            })
            .collect();
        Ok(FileInfo {
            path: path.clone(),
            size,
            linked_from,
        })
    }

    /// How many attachments task `index` of `note` has, as its detail lists them
    /// ([`Session::files_linked_in`] over its span), for its row (R-3.6.39). Most tasks link
    /// nothing: those are answered without resolving anything.
    pub(crate) fn attachment_count(&self, note: &ParsedNote, index: usize) -> u32 {
        let Some(task) = note.tasks.get(index) else {
            return 0;
        };
        let span = task.location.span;
        if !note.links.iter().any(|l| span.contains(l.span)) {
            return 0;
        }
        u32::try_from(self.files_linked_in(note, span).len()).unwrap_or(u32::MAX)
    }

    /// The files linked from the bytes `span` of the note `note`, resolved, in order of
    /// appearance, each once (R-3.10.12).
    pub(crate) fn files_linked_in(
        &self,
        note: &ParsedNote,
        span: crate::model::Span,
    ) -> Vec<VaultPath> {
        let mut seen = BTreeSet::new();
        note.links
            .iter()
            .filter(|l| span.contains(l.span))
            .filter_map(|l| self.file_of(&note.path, l))
            .filter(|p| seen.insert(p.clone()))
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use std::sync::Arc;

    use proptest::prelude::*;

    use super::*;
    use crate::history::ChangeFilter;
    use crate::ids::SeededIdGen;
    use crate::model::LinkSyntax;
    use crate::session::api::TaskAddress;
    use crate::vault::{Fs, ManualClock, MemoryFs, VaultConfig, VaultEnv};

    const APP: Actor = Actor::App;

    fn vp(s: &str) -> VaultPath {
        VaultPath::new(s).unwrap()
    }

    /// A new vault on `fs`, created by the app.
    fn session_on(fs: Arc<dyn Fs>, config: VaultConfig) -> Session {
        let env = VaultEnv {
            clock: Arc::new(ManualClock::new(jiff::Timestamp::constant(
                1_795_600_000,
                0,
            ))),
            id_gen: Box::new(SeededIdGen::new(7)),
        };
        Session::init("v1", fs, config, &APP, env).unwrap()
    }

    fn session_with(config: VaultConfig, notes: &[(&str, &str)]) -> (Session, Arc<MemoryFs>) {
        let fs = Arc::new(MemoryFs::new());
        let mut s = session_on(fs.clone(), config);
        for (p, text) in notes {
            write(&mut s, p, text);
        }
        (s, fs)
    }

    /// Writes a note as the app, whatever it held.
    fn write(s: &mut Session, path: &str, text: &str) {
        let expected = s.read_note(&vp(path)).ok().map(|d| d.hash);
        s.write_note(
            &vp(path),
            expected.as_ref(),
            text,
            &APP,
            crate::session::WriteMode::Strict,
        )
        .unwrap();
    }

    fn session(notes: &[(&str, &str)]) -> (Session, Arc<MemoryFs>) {
        session_with(VaultConfig::new("Personal", "UTC"), notes)
    }

    #[test]
    fn r_3_10_10_adds_a_file_under_its_own_name_and_leaves_the_note_alone() {
        // R-3.10.10, R-3.1.59 (proposal attachments §Q1(a), §Q2(a), §Q3(a))
        let (mut s, fs) = session(&[("Note.md", "# Note\n")]);
        let before = s.read_note(&vp("Note.md")).unwrap().text;
        let first = s
            .add_attachment(&vp("Note.md"), "receipt.pdf", b"one", &APP)
            .unwrap();
        assert_eq!(first.path, vp("attachments/receipt.pdf"));
        assert_eq!(first.link, "![[attachments/receipt.pdf]]");
        assert_eq!(fs.read(&first.path).unwrap().unwrap(), b"one");
        assert_eq!(s.read_note(&vp("Note.md")).unwrap().text, before);
        // Recorded in history as the caller.
        let changes = s
            .changes(&ChangeFilter {
                path: Some(first.path.clone()),
                ..ChangeFilter::default()
            })
            .unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].actor, APP);
        // Taken (in any letter case) with other bytes: numbered before the extension.
        let second = s
            .add_attachment(&vp("Note.md"), "Receipt.PDF", b"two", &APP)
            .unwrap();
        assert_eq!(second.path, vp("attachments/Receipt 2.PDF"));
        let third = s
            .add_attachment(&vp("Note.md"), "receipt.pdf", b"three", &APP)
            .unwrap();
        assert_eq!(third.path, vp("attachments/receipt 3.pdf"));
        // The same bytes as a file in the folder: that file, no copy.
        let again = s
            .add_attachment(&vp("Note.md"), "copy.pdf", b"two", &APP)
            .unwrap();
        assert_eq!(again, second);
        assert!(!fs.exists(&vp("attachments/copy.pdf")).unwrap());
        // A file someone put there by hand is taken into account once reported.
        fs.write_atomic(&vp("attachments/scan.png"), b"by hand")
            .unwrap();
        s.file_changed(&[vp("attachments/scan.png")]).unwrap();
        let by_hand = s
            .add_attachment(&vp("Note.md"), "scan.png", b"pasted", &APP)
            .unwrap();
        assert_eq!(by_hand.path, vp("attachments/scan 2.png"));
        // Unportable names are made portable.
        let odd = s
            .add_attachment(&vp("Note.md"), "C:\\x\\a:b?.txt", b"e", &APP)
            .unwrap();
        assert_eq!(odd.path, vp("attachments/a-b-.txt"));
    }

    #[test]
    fn r_3_10_10_refuses_files_over_32_mib_and_non_notes() {
        // R-3.10.10 (proposal attachments §Q7(a))
        let (mut s, fs) = session(&[("Note.md", "# Note\n")]);
        let big = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
        let e = s
            .add_attachment(&vp("Note.md"), "big.bin", &big, &APP)
            .unwrap_err();
        assert_eq!((e.code, e.field), ("invalid", Some("bytes")));
        assert!(e.message.contains("32 MiB"), "{}", e.message);
        assert!(!fs.exists(&vp("attachments/big.bin")).unwrap());
        let ok = vec![1u8; MAX_ATTACHMENT_BYTES];
        assert!(
            s.add_attachment(&vp("Note.md"), "max.bin", &ok, &APP)
                .is_ok()
        );
        let e = s
            .add_attachment(&vp("x.png"), "a.png", b"a", &APP)
            .unwrap_err();
        assert_eq!(e.code, "invalid");
        let json = serde_json::to_value(ApiError::invalid("x")).unwrap();
        assert!(json.get("field").is_none(), "{json}");
    }

    #[test]
    fn r_3_10_10_refuses_a_file_named_as_a_note_and_writes_nothing() {
        // R-3.10.10 (docs/decisions/2026-11-27-review-answers-attachments-named-as-notes-pasting-text-neste.md):
        // an attachment is never a note, so a `.md` name in any case is refused.
        let (mut s, fs) = session(&[("Note.md", "# Note\n")]);
        let before = fs.list().unwrap();
        for name in ["x.md", "x.MD", "Plan.Md", "dir/y.md"] {
            let e = s
                .add_attachment(&vp("Note.md"), name, b"# not an attachment\n", &APP)
                .unwrap_err();
            assert_eq!((e.code, e.field), ("invalid", Some("file_name")), "{name}");
            assert!(
                e.message.contains("notes are added as notes"),
                "{}",
                e.message
            );
        }
        assert_eq!(fs.list().unwrap(), before);
        assert!(s.files().paths().next().is_none());
        // Through the append as well: the note is not touched.
        let e = s
            .attach_to_note(&vp("Note.md"), "x.md", b"x", None, &APP)
            .unwrap_err();
        assert_eq!(e.field, Some("file_name"));
        assert_eq!(fs.list().unwrap(), before);
        // A name that only contains `.md` is a file like any other.
        assert!(
            s.add_attachment(&vp("Note.md"), "x.md.txt", b"x", &APP)
                .is_ok()
        );
        assert!(s.add_attachment(&vp("Note.md"), "mdx", b"y", &APP).is_ok());
    }

    #[test]
    fn r_3_1_59_the_configured_folder_is_used() {
        // R-3.1.59 (proposal attachments §Q1(a))
        let mut config = VaultConfig::new("Personal", "UTC");
        config.attachments = vp("files/in");
        let (mut s, _) = session_with(config, &[("Note.md", "# Note\n")]);
        let a = s
            .add_attachment(&vp("Note.md"), "x.png", b"x", &APP)
            .unwrap();
        assert_eq!(a.link, "![[files/in/x.png]]");
    }

    #[test]
    fn r_3_10_11_reads_bytes_of_files_only() {
        // R-3.10.11
        let (mut s, fs) = session(&[("Note.md", "# Note\n")]);
        let bytes: Vec<u8> = (0..=255).collect();
        let a = s
            .add_attachment(&vp("Note.md"), "bin.dat", &bytes, &APP)
            .unwrap();
        assert_eq!(s.read_file(&a.path).unwrap(), bytes);
        assert_eq!(
            s.read_file(&vp("attachments/none.png")).unwrap_err().code,
            "notFound"
        );
        assert_eq!(s.read_file(&vp("Note.md")).unwrap_err().code, "invalid");
        assert_eq!(
            s.read_file(&vp(".allmend/config.toml")).unwrap_err().code,
            "invalid"
        );
        assert!(fs.exists(&vp(".allmend/config.toml")).unwrap());
    }

    #[test]
    fn r_3_10_11_lists_files_with_the_notes_linking_to_them() {
        // R-3.10.11, R-3.1.59: embeds, wiki links and markdown links, through the one resolver;
        // a note wins over a file for the same target; `.allmend/` is left out.
        let (mut s, fs) = session(&[]);
        fs.write_atomic(&vp("attachments/a.png"), b"aa").unwrap();
        fs.write_atomic(&vp("docs/b.pdf"), b"bbb").unwrap();
        fs.write_atomic(&vp("unlinked.zip"), b"z").unwrap();
        fs.write_atomic(&vp("plan"), b"a file named like a note")
            .unwrap();
        s.reload().unwrap();
        {
            let notes = [
                ("One.md", "![[attachments/a.png]] and [[B.PDF]]\n[[plan]]\n"),
                (
                    "sub/Two.md",
                    "![pic](../attachments/a.png) [doc](/docs/b.pdf)\n",
                ),
                ("plan.md", "# Plan\n"),
            ];
            for (p, text) in notes {
                write(&mut s, p, text);
            }
        }
        let all = s.list_attachments(None).unwrap();
        let shape: Vec<(&str, u64, Vec<&str>)> = all
            .iter()
            .map(|a| {
                (
                    a.path.as_str(),
                    a.size,
                    a.linked_from.iter().map(VaultPath::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            vec![
                ("attachments/a.png", 2, vec!["One.md", "sub/Two.md"]),
                ("docs/b.pdf", 3, vec!["One.md", "sub/Two.md"]),
                ("plan", 24, vec![]),
                ("unlinked.zip", 1, vec![]),
            ]
        );
        let two: Vec<VaultPath> = s
            .list_attachments(Some(&vp("sub/Two.md")))
            .unwrap()
            .into_iter()
            .map(|a| a.path)
            .collect();
        assert_eq!(two, vec![vp("attachments/a.png"), vp("docs/b.pdf")]);
        assert_eq!(
            s.list_attachments(Some(&vp("Nope.md"))).unwrap_err().code,
            "notFound"
        );
        // The UI resolves an embed to the file (and a note still wins).
        let embed = LinkRef {
            kind: LinkKind::Embed,
            syntax: LinkSyntax::Wiki,
            target: "attachments/a.png".into(),
        };
        assert_eq!(
            s.resolve_link(&vp("One.md"), &embed),
            Some(LinkTarget::File(vp("attachments/a.png")))
        );
        let plan = LinkRef {
            kind: LinkKind::Note,
            syntax: LinkSyntax::Wiki,
            target: "plan".into(),
        };
        assert_eq!(
            s.resolve_link(&vp("One.md"), &plan),
            Some(LinkTarget::Note(vp("plan.md")))
        );
        // A file is not found by its stem.
        let stem = LinkRef {
            target: "unlinked".into(),
            ..plan
        };
        assert_eq!(s.resolve_link(&vp("One.md"), &stem), None);
        // A file removed outside the app leaves the list once reported.
        fs.remove(&vp("unlinked.zip")).unwrap();
        s.file_changed(&[vp("unlinked.zip")]).unwrap();
        assert_eq!(s.list_attachments(None).unwrap().len(), 3);
    }

    /// A session whose vault holds `attachments/a.png`, `b.pdf` and `c.txt`, and no note.
    fn session_with_abc() -> Session {
        let (mut s, fs) = session(&[]);
        for f in [
            "attachments/a.png",
            "attachments/b.pdf",
            "attachments/c.txt",
        ] {
            fs.write_atomic(&vp(f), f.as_bytes()).unwrap();
        }
        s.reload().unwrap();
        s
    }

    /// The task on `line` of `T.md` in vault `v1`.
    fn t_md_task(line: u32) -> TaskAddress {
        TaskAddress {
            vault: "v1".into(),
            path: vp("T.md"),
            line,
            id: None,
        }
    }

    #[test]
    fn r_3_10_12_a_task_lists_the_files_in_its_line_and_subtree() {
        // R-3.10.12 (proposal attachments §Q6(a)): no new syntax; in order, each once.
        let mut s = session_with_abc();
        let text = "- [ ] Pay ![[attachments/b.pdf]]\n  see ![[attachments/a.png]] [[attachments/b.pdf]] [[Other]]\n  - [ ] Sub [x](attachments/a.png)\n- [ ] Next ![[attachments/c.txt]]\n";
        write(&mut s, "T.md", text);
        let task = t_md_task;
        assert_eq!(
            s.get_task(&task(1)).unwrap().attachments,
            vec![vp("attachments/b.pdf"), vp("attachments/a.png")]
        );
        assert_eq!(
            s.get_task(&task(4)).unwrap().attachments,
            vec![vp("attachments/c.txt")]
        );
        let json = serde_json::to_value(s.get_task(&task(4)).unwrap()).unwrap();
        assert_eq!(
            json["attachments"],
            serde_json::json!(["attachments/c.txt"])
        );
        let listed = serde_json::to_value(&s.list_attachments(None).unwrap()[0]).unwrap();
        assert_eq!(
            listed,
            serde_json::json!({ "path": "attachments/a.png", "size": 17, "linkedFrom": ["T.md"] })
        );
    }

    #[test]
    fn r_3_6_39_a_row_counts_the_attachments_its_detail_lists() {
        // R-3.6.39 (decision 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-
        // the-o): the row's paperclip counts what the opened task lists, each file once.
        let mut s = session_with_abc();
        let text = "- [ ] Pay ![[attachments/b.pdf]]\n  see ![[attachments/a.png]] [[attachments/b.pdf]] [[Other]]\n  - [ ] Sub [x](attachments/a.png)\n- [ ] Next ![[attachments/c.txt]]\n- [ ] Plain [[Other]]\n- [ ] Nothing\n";
        write(&mut s, "T.md", text);
        let task = t_md_task;
        let counts: Vec<(u32, usize)> = [1, 3, 4, 5, 6]
            .into_iter()
            .map(|line| {
                let detail = s.get_task(&task(line)).unwrap();
                (detail.task.attachments, detail.attachments.len())
            })
            .collect();
        assert_eq!(counts, vec![(2, 2), (1, 1), (1, 1), (0, 0), (0, 0)]);
        let json = serde_json::to_value(s.get_task(&task(4)).unwrap().task).unwrap();
        assert_eq!(json["attachments"], serde_json::json!(1));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        // Whatever a task links to, its row's count is the number of files its detail lists.
        #[test]
        fn a_row_s_attachment_count_is_its_detail_s(links in proptest::collection::vec(proptest::collection::vec(0usize..5, 0..4), 1..5)) {
            let mut s = session_with_abc();
            let targets = ["![[attachments/a.png]]", "[[attachments/b.pdf]]", "[[Other]]", "![[attachments/missing.png]]", "[b](attachments/b.pdf)"];
            let mut text = String::new();
            for (i, picks) in links.iter().enumerate() {
                let shown: Vec<&str> = picks.iter().map(|&p| targets[p]).collect();
                text.push_str("- [ ] Task ");
                text.push_str(&i.to_string());
                text.push(' ');
                text.push_str(&shown.join(" "));
                text.push('\n');
            }
            write(&mut s, "T.md", &text);
            for line in 1..=u32::try_from(links.len()).unwrap() {
                let detail = s.get_task(&t_md_task(line)).unwrap();
                prop_assert_eq!(detail.task.attachments as usize, detail.attachments.len());
            }
        }
    }

    #[test]
    fn r_3_10_11_sizes_come_from_the_storage_without_reading_files() {
        // R-3.10.11, R-3.10.10: listing sizes and the same-bytes check on an add ask the storage
        // for sizes, so a storage without stamps (the web mirror, allmend-server's store) never copies
        // every file to list them or to add one.
        let fs = Arc::new(crate::vault::TestFs::default());
        let mut s = session_on(fs.clone(), VaultConfig::new("Personal", "UTC"));
        write(&mut s, "Note.md", "# Note\n");
        for n in 1..=20 {
            let bytes = vec![b'x'; n];
            s.add_attachment(&vp("Note.md"), &format!("f{n}.bin"), &bytes, &APP)
                .unwrap();
        }
        let before = fs.reads_under("attachments");
        let listed = s.list_attachments(None).unwrap();
        assert_eq!(listed.len(), 20);
        assert_eq!(listed[0].size, 1);
        assert_eq!(fs.reads_under("attachments"), before, "listing read files");
        // A new size: no file in the folder is read. The same size as one file: only that one.
        s.add_attachment(&vp("Note.md"), "new.bin", &[b'y'; 21], &APP)
            .unwrap();
        // Only the write's own look at the new name.
        assert_eq!(
            fs.reads_under("attachments"),
            before + 1,
            "an add read files of another size"
        );
        let again = s
            .add_attachment(&vp("Note.md"), "copy.bin", &[b'x'; 5], &APP)
            .unwrap();
        assert_eq!(again.path, vp("attachments/f5.bin"));
        assert_eq!(fs.reads_under("attachments"), before + 2);
    }

    #[test]
    fn r_3_6_36_every_embed_form_names_its_file() {
        // R-3.6.36, R-3.1.23, R-3.1.24, R-3.2.22, R-3.1.59: what the editor's embeds resolve,
        // with the files put there by hand (outside the app) and reported by the watcher.
        let note = "notes/sub/Trip.md";
        let body = "# Trip\n\n![[attachments/x.png]]\n![[x.png]]\n![[x.png|a map]]\n\
                    ![alt](../../attachments/x.png)\n![alt](../../images/y.png)\n![[my pic.png]]\n\
                    ![alt](../../attachments/my%20pic.png)\n![alt](<../../attachments/my pic.png>)\n\
                    ![alt](/attachments/x.png)\n";
        let (mut s, fs) = session(&[(note, body)]);
        let resolved = |s: &Session| -> Vec<Option<String>> {
            let parsed = s.read_note(&vp(note)).unwrap().parsed;
            parsed
                .links
                .iter()
                .map(|l| {
                    let r = LinkRef {
                        kind: l.kind,
                        syntax: l.syntax,
                        target: l.target.clone(),
                    };
                    match s.resolve_link(&vp(note), &r) {
                        Some(LinkTarget::File(p)) => Some(p.as_str().to_owned()),
                        _ => None,
                    }
                })
                .collect()
        };
        // Before the files exist, nothing resolves.
        assert!(resolved(&s).iter().all(Option::is_none));
        let files = [
            "attachments/x.png",
            "images/y.png",
            "attachments/my pic.png",
        ];
        for f in files {
            fs.write_atomic(&vp(f), b"png").unwrap();
        }
        s.file_changed(&files.map(vp)).unwrap();
        let x = Some("attachments/x.png".to_owned());
        let pic = Some("attachments/my pic.png".to_owned());
        assert_eq!(
            resolved(&s),
            [
                x.clone(),
                x.clone(),
                x.clone(),
                x.clone(),
                Some("images/y.png".to_owned()),
                pic.clone(),
                pic.clone(),
                pic,
                x
            ]
        );
        // The `|` text of an embed is its alt text, not part of its target.
        let parsed = s.read_note(&vp(note)).unwrap().parsed;
        assert_eq!(parsed.links[2].target, "x.png");
        assert_eq!(parsed.links[2].text.as_deref(), Some("a map"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Any file name gives a portable path in the folder that no other file has (letter case
        /// ignored) and a link naming exactly that path; the note is never changed (R-3.1.59).
        /// A name ending in `.md` is refused and writes nothing (R-3.10.10).
        #[test]
        fn any_name_gives_a_portable_unique_path(
            names in proptest::collection::vec(
                prop_oneof!["\\PC{0,40}", "\\PC{0,20}\\.[mM][dD]"], 1..6,
            ),
        ) {
            let (mut s, fs) = session(&[("Note.md", "# Note\n\nkeep me\n")]);
            let mut seen = BTreeSet::new();
            for (i, name) in names.iter().enumerate() {
                let bytes = format!("file {i}");
                if is_note_name(name) || is_note_name(&attachment_name(&vp("attachments"), name)) {
                    let before = fs.list().unwrap();
                    let e = s.add_attachment(&vp("Note.md"), name, bytes.as_bytes(), &APP).unwrap_err();
                    prop_assert_eq!(e.field, Some("file_name"));
                    prop_assert_eq!(fs.list().unwrap(), before);
                    continue;
                }
                let a = s.add_attachment(&vp("Note.md"), name, bytes.as_bytes(), &APP).unwrap();
                prop_assert!(a.path.as_str().starts_with("attachments/"));
                prop_assert!(seen.insert(a.path.case_key()), "{} twice", a.path);
                prop_assert_eq!(fs.read(&a.path).unwrap().unwrap(), bytes.as_bytes());
                let parsed = ParsedNote::parse(vp("n.md"), a.link.clone());
                prop_assert_eq!(parsed.links.len(), 1);
                prop_assert_eq!(&parsed.links[0].target, a.path.as_str());
                prop_assert_eq!(parsed.links[0].kind, LinkKind::Embed);
            }
            prop_assert_eq!(s.read_note(&vp("Note.md")).unwrap().text, "# Note\n\nkeep me\n");
        }

        /// Reuse never links to a file with other bytes: whatever is added, the returned path
        /// holds exactly the added bytes (R-3.1.59).
        #[test]
        fn reuse_never_links_to_other_bytes(
            adds in proptest::collection::vec(("[ab]{1,2}\\.png", proptest::collection::vec(0u8..3, 0..3)), 1..12),
        ) {
            let (mut s, fs) = session(&[("Note.md", "# Note\n")]);
            for (name, bytes) in adds {
                let a = s.add_attachment(&vp("Note.md"), &name, &bytes, &APP).unwrap();
                prop_assert_eq!(fs.read(&a.path).unwrap().unwrap(), bytes);
            }
        }
    }
}
