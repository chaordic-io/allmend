// SPDX-License-Identifier: AGPL-3.0-or-later
//! The attachment commands (R-3.10.10 to R-3.10.13): adding a file, reading one's bytes,
//! listing them, and opening one in the system app. Bytes cross the bridge as raw binary, not
//! JSON: an add sends the file as the request body (its other arguments percent-encoded in
//! headers, since headers are ASCII), a read answers with an `ArrayBuffer`
//! (`app/src/core/tauri.ts`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tauri::State;
use tauri::ipc::{InvokeBody, Request, Response};
use vault_core::paths::{VaultPath, is_attachment};
use vault_core::session::ApiError;
use vault_core::session::api::{AddedAttachment, AttachmentInfo, FileInfo, TaskAddress};

use crate::core::Vaults;

/// The header carrying the vault id of an add, percent-encoded (`encodeURIComponent`).
pub const VAULT_HEADER: &str = "x-vault";
/// The header carrying the note an add is for, percent-encoded.
pub const NOTE_HEADER: &str = "x-note";
/// The header carrying the added file's name, percent-encoded.
pub const FILE_NAME_HEADER: &str = "x-file-name";
/// The header carrying the folder a file is added to, percent-encoded (`""`: the root).
pub const FOLDER_HEADER: &str = "x-folder";
/// The header carrying the task a file is attached to, its address as JSON, percent-encoded.
pub const TASK_HEADER: &str = "x-task";

/// File types the shell never hands to the system app, because opening them runs them or
/// launches code (programs, scripts, installers, shortcuts, compiled help, disk images that mount
/// and show a program): a file someone else synced into a shared vault must not run on a click
/// (assumed 2026-11-27, not confirmed). Compared ignoring case. On Unix a file with an execute
/// bit is refused too unless its extension is a known document type ([`is_program`]).
pub const NEVER_OPENED: &[&str] = &[
    "action",
    "ade",
    "adp",
    "apk",
    "app",
    "appimage",
    "applescript",
    "application",
    "appref-ms",
    "appx",
    "appxbundle",
    "bash",
    "bat",
    "bin",
    "cab",
    "chm",
    "cmd",
    "com",
    "command",
    "cpl",
    "csh",
    "deb",
    "desktop",
    "diagcab",
    "dll",
    "dmg",
    "elf",
    "exe",
    "fish",
    "gadget",
    "hta",
    "img",
    "inf",
    "ins",
    "ipa",
    "iso",
    "jar",
    "jnlp",
    "js",
    "jse",
    "ksh",
    "library-ms",
    "lnk",
    "mde",
    "mjs",
    "msc",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "mst",
    "osx",
    "pif",
    "pkg",
    "pl",
    "ps1",
    "psm1",
    "py",
    "rb",
    "reg",
    "rpm",
    "run",
    "scf",
    "scpt",
    "scptd",
    "scr",
    "search-ms",
    "settingcontent-ms",
    "sh",
    "shb",
    "shs",
    "terminal",
    "tool",
    "url",
    "vb",
    "vbe",
    "vbs",
    "vhd",
    "vhdx",
    "workflow",
    "ws",
    "wsb",
    "wsc",
    "wsf",
    "wsh",
    "xbap",
    "xpi",
    "zsh",
];

/// How the shell opens a file in the system app; tests replace it so nothing is launched.
type OpenFn = dyn Fn(&Path) -> std::io::Result<()> + Send + Sync;

/// The system opener, replaceable for tests.
pub struct FileOpener(Mutex<Arc<OpenFn>>);

impl std::fmt::Debug for FileOpener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileOpener").finish_non_exhaustive()
    }
}

impl Default for FileOpener {
    fn default() -> Self {
        Self(Mutex::new(Arc::new(system_open)))
    }
}

impl FileOpener {
    /// Opens files with `open` from now on (tests record instead of launching).
    pub fn replace(&self, open: impl Fn(&Path) -> std::io::Result<()> + Send + Sync + 'static) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(open);
    }

    pub(crate) fn open(&self, path: &Path) -> std::io::Result<()> {
        let f = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        f(path)
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn system_open(path: &Path) -> std::io::Result<()> {
    open::that_detached(path)
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn system_open(_path: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "opening files in another app comes with the mobile shells (phase 3)",
    ))
}

fn vault_path(path: &str) -> Result<VaultPath, ApiError> {
    VaultPath::new(path).map_err(|e| ApiError::invalid(e.to_string()).with_field("path"))
}

/// Decodes `%XX` escapes (what `encodeURIComponent` writes) into UTF-8 text.
///
/// # Errors
/// A bad escape or bytes that are not UTF-8.
pub fn percent_decode(text: &str) -> Result<String, ApiError> {
    let bad = || ApiError::invalid(format!("`{text}` is not percent-encoded UTF-8"));
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = text.get(i + 1..i + 3).ok_or_else(bad)?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| bad())?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| bad())
}

/// The file an add sends: the raw request body.
fn raw_body<'a>(request: &'a Request<'_>) -> Result<&'a [u8], ApiError> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(bytes),
        InvokeBody::Json(_) => Err(ApiError::invalid(
            "the file must be sent as the raw request body",
        )
        .with_field("bytes")),
    }
}

fn header(request: &Request<'_>, name: &'static str) -> Result<String, ApiError> {
    let value = request.headers().get(name).ok_or_else(|| {
        ApiError::invalid(format!("the `{name}` header is missing")).with_field(name)
    })?;
    let text = value.to_str().map_err(|_| {
        ApiError::invalid(format!("the `{name}` header is not ASCII")).with_field(name)
    })?;
    percent_decode(text).map_err(|e| e.with_field(name))
}

/// Adds a file to the vault's attachments folder as the app (R-3.10.10). The request body is
/// the file's bytes, raw; the vault, the note and the file name come percent-encoded in the
/// [`VAULT_HEADER`], [`NOTE_HEADER`] and [`FILE_NAME_HEADER`] headers. The note itself is not
/// changed: the UI inserts the returned link.
///
/// # Errors
/// As the session's `add_attachment`; `invalid` for a body that is not raw bytes or a missing
/// header.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_add_attachment(
    vaults: State<'_, Vaults>,
    request: Request<'_>,
) -> Result<AddedAttachment, ApiError> {
    let bytes = raw_body(&request)?;
    let vault = header(&request, VAULT_HEADER)?;
    let note = vault_path(&header(&request, NOTE_HEADER)?)?;
    let file_name = header(&request, FILE_NAME_HEADER)?;
    vaults.get(&vault)?.session().add_attachment(
        &note,
        &file_name,
        bytes,
        &vault_core::history::Actor::App,
    )
}

/// Attaches a file to a task as the app (R-3.6.39): copies it into the attachments folder and
/// writes its link into the task's `Context:` list, as the session's `attach_to_task_at`. The
/// request body is the file's bytes, raw; the task's address (JSON, with its vault) and the file
/// name come percent-encoded in the [`TASK_HEADER`] and [`FILE_NAME_HEADER`] headers.
///
/// # Errors
/// As the session's `attach_to_task_at`; `invalid` for a body that is not raw bytes, a missing
/// header or an address that is not one.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_attach_to_task(
    vaults: State<'_, Vaults>,
    request: Request<'_>,
) -> Result<AddedAttachment, ApiError> {
    let bytes = raw_body(&request)?;
    let task: TaskAddress = serde_json::from_str(&header(&request, TASK_HEADER)?).map_err(|e| {
        ApiError::invalid(format!("the task is not an address: {e}")).with_field(TASK_HEADER)
    })?;
    let file_name = header(&request, FILE_NAME_HEADER)?;
    vaults.get(&task.vault)?.session().attach_to_task_at(
        &task,
        &file_name,
        bytes,
        &vault_core::history::Actor::App,
    )
}

/// Adds a file to a folder as the app (R-3.10.26, R-3.10.27): the request body is the file's
/// bytes, raw; the vault, the folder and the file name come percent-encoded in the
/// [`VAULT_HEADER`], [`FOLDER_HEADER`] and [`FILE_NAME_HEADER`] headers. A taken name is
/// refused, never overwritten.
///
/// # Errors
/// As the session's `add_file`; `invalid` for a body that is not raw bytes or a missing header.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_add_file(
    vaults: State<'_, Vaults>,
    request: Request<'_>,
) -> Result<AddedAttachment, ApiError> {
    let bytes = raw_body(&request)?;
    let vault = header(&request, VAULT_HEADER)?;
    let folder = header(&request, FOLDER_HEADER)?;
    let file_name = header(&request, FILE_NAME_HEADER)?;
    vaults.get(&vault)?.session().add_file(
        &folder,
        &file_name,
        bytes,
        &vault_core::history::Actor::App,
    )
}

/// The bytes of a vault file that is not a note (R-3.10.11), as an `ArrayBuffer`.
///
/// # Errors
/// As the session's `read_file`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_read_file(
    vaults: State<'_, Vaults>,
    vault: String,
    path: String,
) -> Result<Response, ApiError> {
    let bytes = vaults
        .get(&vault)?
        .session()
        .read_file(&vault_path(&path)?)?;
    Ok(Response::new(bytes))
}

/// The vault's files that are not notes, with the notes linking to them (R-3.10.11); with
/// `note`, only those that note links to.
///
/// # Errors
/// As the session's `list_attachments`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_list_attachments(
    vaults: State<'_, Vaults>,
    vault: String,
    note: Option<String>,
) -> Result<Vec<AttachmentInfo>, ApiError> {
    let note = note.as_deref().map(vault_path).transpose()?;
    vaults
        .get(&vault)?
        .session()
        .list_attachments(note.as_ref())
}

/// One file that is not a note, for its page (R-3.6.63): its size and the notes linking to it,
/// by title.
///
/// # Errors
/// As the session's `file_info`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_file_info(
    vaults: State<'_, Vaults>,
    vault: String,
    path: String,
) -> Result<FileInfo, ApiError> {
    let path = vault_path(&path)?;
    vaults.get(&vault)?.session().file_info(&path)
}

/// Document types the system opener hands to a viewer by their extension, whatever the file's
/// permissions: an execute bit on one of these (every file on an exFAT, FAT or NTFS drive or an
/// SMB share has one) runs nothing. Compared ignoring case.
pub const DOCUMENT_TYPES: &[&str] = &[
    "aac", "avif", "bmp", "csv", "doc", "docx", "epub", "flac", "gif", "heic", "jpeg", "jpg",
    "json", "key", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "numbers", "odg", "odp", "ods", "odt",
    "ogg", "opus", "pages", "pdf", "png", "ppt", "pptx", "rtf", "svg", "tif", "tiff", "tsv", "txt",
    "wav", "webm", "webp", "xls", "xlsx", "xml", "zip",
];

/// Whether the file is a program by its permissions: on Unix, any execute bit (git and
/// Syncthing keep it, and the system opener runs such a file) on a file with no extension or
/// one that is not a known document type ([`DOCUMENT_TYPES`]).
#[cfg(unix)]
fn is_program(meta: &std::fs::Metadata, extension: Option<&str>) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o111 != 0
        && !extension.is_some_and(|e| DOCUMENT_TYPES.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Off Unix a file's permissions say nothing about running it: its type ([`NEVER_OPENED`]) does.
#[cfg(not(unix))]
fn is_program(_meta: &std::fs::Metadata, _extension: Option<&str>) -> bool {
    false
}

/// The file on disk `path` names in the vault folder `root`, checked: a file that is not a
/// note and not under `.allmend/`, of a type that does not run when opened ([`NEVER_OPENED`], and
/// on Unix no execute bit unless a known document type), that exists, and that is reached through no symbolic link (R-3.3.1,
/// docs/decisions/2026-11-27-paths-through-a-symlink-are-refused.md), so the file opened is the
/// file checked. The vault's root folder itself may be a link. The path is returned without
/// Windows' verbatim prefix, as the user knows it (portable paths).
///
/// # Errors
/// `invalid` for every refused path, `notFound` for a missing file.
pub fn openable(root: &Path, path: &str) -> Result<PathBuf, ApiError> {
    let p = vault_path(path)?;
    let refused = |why: &str| ApiError::invalid(format!("`{p}` {why}")).with_field("path");
    if !is_attachment(&p) {
        return Err(refused(&format!(
            "is a note or under `{}/`; only attachments are opened",
            vault_core::vault::VAULT_DIR
        )));
    }
    if p.extension()
        .is_some_and(|e| NEVER_OPENED.iter().any(|x| x.eq_ignore_ascii_case(e)))
    {
        return Err(refused("is a program or script; the app does not open it"));
    }
    let missing = |e: &std::io::Error| ApiError::not_found(format!("no file `{p}`: {e}"));
    let root = crate::core::simplified(root.canonicalize().map_err(|e| missing(&e))?);
    let mut file = root.clone();
    let mut meta = None;
    for segment in p.segments() {
        file.push(segment);
        let m = std::fs::symlink_metadata(&file).map_err(|e| missing(&e))?;
        // On Windows a junction is a symbolic link here too, as in vault-core (R-3.3.1); other
        // reparse points (cloud placeholders) are plain files.
        if m.file_type().is_symlink() {
            return Err(refused(
                "goes through a symbolic link; the app does not open it",
            ));
        }
        meta = Some(m);
    }
    let Some(meta) = meta.filter(std::fs::Metadata::is_file) else {
        return Err(refused("is not a file inside the vault"));
    };
    if is_program(&meta, p.extension()) {
        return Err(refused("is a program or script; the app does not open it"));
    }
    Ok(file)
}

/// Opens a vault file that is not a note in the system app (R-3.10.13): only files inside that
/// vault, never under `.allmend/`, never a program or script ([`openable`]).
///
/// # Errors
/// As [`openable`]; `io` when the system could not open it.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_open_file(
    vaults: State<'_, Vaults>,
    opener: State<'_, FileOpener>,
    vault: String,
    path: String,
) -> Result<(), ApiError> {
    let open = vaults.get(&vault)?;
    let file = openable(open.root(), &path)?;
    opener
        .open(&file)
        .map_err(|e| ApiError::io(format!("could not open `{path}`: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decoding_reverses_encode_uri_component() {
        assert_eq!(
            percent_decode("Pasted%20image%20%C3%A9%2F1.png")
                .ok()
                .as_deref(),
            Some("Pasted image é/1.png")
        );
        assert_eq!(percent_decode("plain").ok().as_deref(), Some("plain"));
        for bad in ["%", "%4", "%zz", "%C3"] {
            assert_eq!(
                percent_decode(bad).err().map(|e| e.code),
                Some("invalid"),
                "{bad}"
            );
        }
    }

    #[test]
    fn r_3_10_13_only_attachments_inside_the_vault_open() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = dir.path().join("v");
        let write = |p: &str| {
            let f = root.join(p);
            std::fs::create_dir_all(f.parent().unwrap_or(&root)).unwrap_or_else(|e| panic!("{e}"));
            std::fs::write(f, b"x").unwrap_or_else(|e| panic!("{e}"));
        };
        write("attachments/a.pdf");
        write("Note.md");
        write(".allmend/config.toml");
        write("attachments/run.EXE");
        std::fs::write(dir.path().join("outside.pdf"), b"x").unwrap_or_else(|e| panic!("{e}"));
        assert!(openable(&root, "attachments/a.pdf").is_ok());
        let code = |p: &str| openable(&root, p).err().map(|e| e.code);
        assert_eq!(code("Note.md"), Some("invalid"));
        assert_eq!(code(".allmend/config.toml"), Some("invalid"));
        assert_eq!(code("attachments/run.EXE"), Some("invalid"));
        assert_eq!(code("../outside.pdf"), Some("invalid"));
        assert_eq!(code("/etc/passwd"), Some("invalid"));
        assert_eq!(code("attachments/missing.pdf"), Some("notFound"));
        assert_eq!(code("attachments"), Some("invalid"));
        // Types that launch code when opened, and a plain file with no extension (not a program).
        write("attachments/help.CHM");
        write("attachments/disk.vhdx");
        write("attachments/README");
        assert_eq!(code("attachments/help.CHM"), Some("invalid"));
        assert_eq!(code("attachments/disk.vhdx"), Some("invalid"));
        assert!(openable(&root, "attachments/README").is_ok());
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt as _, symlink};
            symlink(dir.path().join("outside.pdf"), root.join("link.pdf"))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(code("link.pdf"), Some("invalid"));
            // A link inside the vault to a script, or into `.allmend/`, under an innocent name: the
            // checks see the file opened, not only the name asked for (R-3.3.1).
            write("payload.sh");
            symlink(root.join("payload.sh"), root.join("attachments/report.pdf"))
                .unwrap_or_else(|e| panic!("{e}"));
            symlink(
                root.join(".allmend/config.toml"),
                root.join("attachments/notes.txt"),
            )
            .unwrap_or_else(|e| panic!("{e}"));
            symlink(root.join("attachments"), root.join("files")).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(code("attachments/report.pdf"), Some("invalid"));
            assert_eq!(code("attachments/notes.txt"), Some("invalid"));
            assert_eq!(code("files/a.pdf"), Some("invalid"));
            // An executable with no extension (its exec bit kept by git or Syncthing) runs when
            // opened: refused, whatever its name.
            write("attachments/invoice");
            let exe = root.join("attachments/invoice");
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(code("attachments/invoice"), Some("invalid"));
            // ... and so with a type that is no document, but a document with an execute bit (every
            // file on an exFAT, FAT or NTFS drive or an SMB share) opens in its viewer.
            for p in [
                "attachments/a.pdf",
                "attachments/data.CSV",
                "attachments/run.xyz",
            ] {
                write(p);
                std::fs::set_permissions(root.join(p), std::fs::Permissions::from_mode(0o777))
                    .unwrap_or_else(|e| panic!("{e}"));
            }
            assert!(openable(&root, "attachments/a.pdf").is_ok());
            assert!(openable(&root, "attachments/data.CSV").is_ok());
            assert_eq!(code("attachments/run.xyz"), Some("invalid"));
            // The vault's root folder itself may be a link.
            let linked_root = dir.path().join("linked");
            symlink(&root, &linked_root).unwrap_or_else(|e| panic!("{e}"));
            assert!(openable(&linked_root, "attachments/a.pdf").is_ok());
        }
    }

    #[cfg(windows)]
    #[test]
    fn r_3_10_13_the_opened_file_has_no_verbatim_prefix() {
        // Portable paths (docs/spec/01-vault-format.md): the system app gets `C:\...`, not
        // `\\?\C:\...`, which many document apps cannot open.
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(dir.path().join("a.pdf"), b"x").unwrap_or_else(|e| panic!("{e}"));
        let file = openable(dir.path(), "a.pdf").unwrap_or_else(|e| panic!("{e:?}"));
        assert!(!file.to_string_lossy().starts_with(r"\\?\"), "{file:?}");
        assert!(file.is_file());
    }
}
