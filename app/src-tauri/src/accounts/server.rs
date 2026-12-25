// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a server offers and what its Server page does, in the desktop shell
//! (docs/proposals/app-sync.md §3.16): finding a server from an email address or a domain
//! (R-3.8.22), `GET /info` (R-3.8.20), accepting an invite (R-3.8.8), and the Server page
//! (R-3.6.175): the operator's accounts, who else runs the server, who may sign up, and
//! disabling and removing accounts (R-3.8.23), and a vault's history archive exported to a
//! file and imported from one (R-3.8.24). The requests are `vault_core::sync::account`'s, as the
//! CLI's; the certificate rules are the shell's (R-3.4.33). An archive goes between the server
//! and a file the user picks in the system's dialog, streamed, so neither the page nor the shell
//! holds it whole; the page never names a path.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::DialogExt;
use vault_core::sync::account::{
    self, AccountApi, ApiFailure, FindError, ImportedVault, InviteOutcome, ServerInfo, ServerPage,
    SignupChoice,
};

use super::{Accounts, AccountsError, Connection, address_error, blocking, tls};

/// Which of the archive dialogs is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialog {
    /// Where an export is saved.
    Save,
    /// The archive an import reads.
    Open,
}

/// How an archive dialog is answered.
#[derive(Debug, Clone, Default)]
enum Answer {
    /// By the user, in the system's dialog.
    #[default]
    System,
    /// With this file, or cancelled (`None`): a test's answer.
    Given(Option<PathBuf>),
}

/// The file an archive dialog answers with: the system's dialog, unless a test gave the answer
/// ([`ArchiveFiles::answer_with`]), as the dialog can't be driven from a test.
#[derive(Default)]
pub struct ArchiveFiles(Mutex<Answer>);

impl ArchiveFiles {
    /// Every archive dialog answers `path` from now on (`None`: cancelled). Tests only.
    pub fn answer_with(&self, path: Option<PathBuf>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Answer::Given(path);
    }

    fn answer(&self) -> Answer {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The file the user picks in `dialog` (`name` suggested for a save); `None` when cancelled.
/// Runs on the calling thread, which is never the main one (a command's worker).
fn pick<R: Runtime>(app: &AppHandle<R>, dialog: Dialog, name: &str) -> Option<PathBuf> {
    if let Answer::Given(answer) = app.state::<ArchiveFiles>().answer() {
        return answer;
    }
    let files = app
        .dialog()
        .file()
        .add_filter("Allmend history", &["jsonl"]);
    let picked = match dialog {
        Dialog::Save => files.set_file_name(name).blocking_save_file(),
        Dialog::Open => files.blocking_pick_file(),
    };
    picked.and_then(|path| path.into_path().ok())
}

/// How long the discovery document may take (R-3.8.22).
const DISCOVERY_TIMEOUT: std::time::Duration = account::ACCOUNT_TIMEOUT;

/// The server `text` names (R-3.8.22): a server's address as it is (canonical), else the server
/// an email address's or a domain's discovery document names, which the app must then be allowed
/// to talk to as any address typed (R-3.4.33).
fn find(text: &str) -> Result<String, AccountsError> {
    find_resolving(text, None)
}

/// [`find`], with the domain of `resolve` taken to be at its address ([`tls::discovery_client`]).
fn find_resolving(
    text: &str,
    resolve: Option<(&str, std::net::SocketAddr)>,
) -> Result<String, AccountsError> {
    if let Ok(server) = tls::server_address(text) {
        return Ok(server);
    }
    let not_an_address = || address_error(&tls::AddressProblem::NotAServer);
    let Some(url) = account::discovery_url(text) else {
        // An address the app may not talk to says why (plain `http` to another computer).
        return Err(tls::server_address(text)
            .err()
            .map_or_else(not_an_address, |p| address_error(&p)));
    };
    let (client, seen) =
        tls::discovery_client(url.starts_with("https://"), DISCOVERY_TIMEOUT, resolve)
            .map_err(|e| AccountsError::new("internal", e))?;
    let found = account::find_server(&client, text).map_err(|e| {
        let refused_certificate = seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .is_some();
        let message = e.to_string();
        match e {
            // A domain's certificate is never accepted, only a server's (R-3.4.33).
            FindError::Unreachable { .. } if refused_certificate => {
                AccountsError::new("certificate", message).on("server")
            }
            FindError::Unreachable { .. } => AccountsError::new("unavailable", message),
            FindError::NoServer { .. } | FindError::NotAnAddress(_) => {
                AccountsError::new("invalidAddress", message).on("server")
            }
        }
    })?;
    tls::server_address(&found).map_err(|p| address_error(&p))
}

/// The server `text` names (R-3.8.22): for a server's address, that address (canonical, nothing
/// asked); for an email address or a domain, the server its domain publishes in
/// `/.well-known/allmend`, followed through redirects, over `https` (`http` only on this
/// computer).
///
/// # Errors
/// `invalidAddress` (field `server`) for text that is none of those, or a domain that names no
/// server; `plainHttp` for a server named over plain `http` on another computer; `certificate`
/// when the domain's certificate isn't trusted; `unavailable` when the domain can't be reached.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_find_server(text: String) -> Result<String, AccountsError> {
    blocking(|| find(&text))
}

/// What `server` offers (`GET /info`, R-3.8.20), with no sign-in: `None` when it doesn't say
/// (an older server).
///
/// # Errors
/// `invalidAddress`, `plainHttp`; `certificate`; `unavailable`; `refused`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_info(
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<Option<ServerInfo>, AccountsError> {
    let store = accounts.store();
    blocking(move || {
        let connection = Connection::open(store, &server)?;
        connection.api.info().map_err(|e| connection.failure(e))
    })
}

/// Accepts the invite with `token` on `server`, signed in (R-3.8.8, R-3.8.22): the vault
/// joined, or why not (expired, used or withdrawn, for another email address, a member already,
/// the vault at its member quota). The vault is then one of the account's server vaults, opened
/// from Open from server.
///
/// # Errors
/// `notSignedIn`; `signedOut`; `certificate`; `unavailable`; `refused`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_accept_invite<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    token: String,
) -> Result<InviteOutcome, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        Connection::open(store, &server)?.signed(|api, t| api.accept_invite(t, &token))
    });
    super::then_sync(&app, &server, false, result)
}

/// The Server page of `server` (R-3.6.175): whether this account runs it, every account for
/// its operator (R-3.8.23), and the vaults this account owns there.
///
/// # Errors
/// `notSignedIn`; `signedOut`; `certificate`; `unavailable`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_server_page<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<ServerPage, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| Connection::open(store, &server)?.signed(AccountApi::server_page));
    super::then_sync(&app, &server, false, result)
}

/// An operator's change to `server` (R-3.8.23), made with this computer's sign-in. Nothing of
/// this computer's vaults changes with it.
fn operator_change<R: Runtime>(
    app: &AppHandle<R>,
    accounts: &State<'_, Accounts>,
    server: &str,
    call: impl FnOnce(&AccountApi, &str) -> Result<(), ApiFailure> + Send,
) -> Result<(), AccountsError> {
    let store = accounts.store();
    let result = blocking(|| Connection::open(store, server)?.signed(call));
    super::then_sync(app, server, false, result)
}

/// For an operator of `server` (R-3.8.23): makes `user_id` an operator too, or with `operator`
/// false steps this account (`user_id`, its own id) down from the role.
///
/// # Errors
/// `notSignedIn`; `signedOut`; `certificate`; `unavailable`; `refused` with the server's code:
/// `last_operator` for the last operator who can sign in stepping down, `forbidden` for another
/// operator's role, `not_found` for no such account or a caller who is no operator.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_set_operator<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    user_id: String,
    operator: bool,
) -> Result<(), AccountsError> {
    operator_change(&app, &accounts, &server, |api, t| {
        api.set_operator(t, &user_id, operator)
    })
}

/// For an operator of `server` (R-3.8.23): who may sign up from now on, anyone (`open`) or only
/// with an invite (`invite`); the config file's mode chosen lets the file hold again.
///
/// # Errors
/// `notSignedIn`; `signedOut`; `certificate`; `unavailable`; `refused` (`not_found` for a caller
/// who is no operator).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_set_signup<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    mode: SignupChoice,
) -> Result<(), AccountsError> {
    operator_change(&app, &accounts, &server, |api, t| {
        api.set_signup(t, mode).map(drop)
    })
}

/// For an operator of `server` (R-3.8.23): disables another account (it can't sign in, its
/// devices and agent tokens are refused; nothing is removed), or with `disabled` false enables
/// it again.
///
/// # Errors
/// `notSignedIn`; `signedOut`; `certificate`; `unavailable`; `refused` with the server's code:
/// `forbidden` for this account's own, `last_operator`, `not_found`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_set_account_disabled<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    user_id: String,
    disabled: bool,
) -> Result<(), AccountsError> {
    operator_change(&app, &accounts, &server, |api, t| {
        api.set_account_disabled(t, &user_id, disabled)
    })
}

/// For an operator of `server` (R-3.8.23): removes another account with its devices, agent
/// tokens, memberships and the invites it sent.
///
/// # Errors
/// `notSignedIn`; `signedOut`; `certificate`; `unavailable`; `refused` with the server's code:
/// `account_owner` while it is the account owner of a vault, `forbidden` for this account's
/// own, `not_found`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_remove_account<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    user_id: String,
) -> Result<(), AccountsError> {
    operator_change(&app, &accounts, &server, |api, t| {
        api.remove_account(t, &user_id)
    })
}

/// A file of this computer that couldn't be read or written: `vaultIo`, as the vaults' own
/// files are (not `io`, the sign-in kept in the keychain).
fn file_error(path: &Path, e: &std::io::Error) -> AccountsError {
    AccountsError::new("vaultIo", format!("{}: {e}", path.display()))
}

/// Copies `from` into `to`; a failed read is the server's (`unavailable`: the answer was cut
/// short), a failed write this computer's.
fn copy(from: &mut impl Read, to: &mut impl Write, path: &Path) -> Result<(), AccountsError> {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let n = match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                return Err(AccountsError::new(
                    "unavailable",
                    format!("the export was cut short: {e}"),
                ));
            }
        };
        let chunk = buffer.get(..n).unwrap_or_default();
        to.write_all(chunk).map_err(|e| file_error(path, &e))?;
    }
}

/// Writes `archive` to `target` (R-3.8.24): into a new file beside it, renamed over it once the
/// whole archive is there, so an export cut short never leaves half an archive under its name.
fn save(archive: &mut impl Read, target: &Path) -> Result<(), AccountsError> {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.part", std::process::id()));
    let temp = target.with_file_name(name);
    let written = (|| {
        let mut file = std::fs::File::create(&temp).map_err(|e| file_error(&temp, &e))?;
        copy(archive, &mut file, &temp)?;
        file.sync_all().map_err(|e| file_error(&temp, &e))?;
        std::fs::rename(&temp, target).map_err(|e| file_error(target, &e))
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp); // Best effort: the write's error is the one reported.
    }
    written
}

/// Exports the vault `vault_id` of `server` with its history (R-3.8.24): the user picks where,
/// `file_name` suggested, and the archive is streamed there from the server. Whether it was
/// saved: `false` when the user cancelled, which drops the answer already requested and writes
/// no file. Asked of the server before the dialog, so a vault gone or a sign-in ended is said in the page, not after a file
/// was picked.
///
/// # Errors
/// `notSignedIn`; `signedOut`; `refused` for a vault the account can't read (the server's 404); `certificate`; `unavailable`, also when the archive was cut short (no file is
/// left); `vaultIo` when the file can't be written.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_export_vault<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    vault_id: String,
    file_name: String,
) -> Result<bool, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let connection = Connection::open(store, &server)?;
        let mut archive = connection.signed(|api, t| api.export_vault(t, &vault_id))?;
        let Some(target) = pick(&app, Dialog::Save, &file_name) else {
            return Ok(false);
        };
        save(&mut archive, &target)?;
        Ok(true)
    });
    super::then_sync(&app, &server, false, result)
}

/// Imports a history archive the user picks as a new vault of this account on `server`
/// (R-3.8.24), streamed from the file, named as the archive says: the vault imported, `None`
/// when the user cancelled. The vault is then opened from Open from server.
///
/// # Errors
/// `notSignedIn`; `signedOut`; `refused` with the server's code (`invalid_archive`,
/// `archive_incomplete` with the files it lacks in `paths`, `payload_too_large`), or with field
/// `quota` (R-3.8.21); `certificate`; `unavailable`; `vaultIo` when the file can't be read.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_import_vault<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<Option<ImportedVault>, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let connection = Connection::open(store, &server)?;
        let Some(source) = pick(&app, Dialog::Open, "") else {
            return Ok(None);
        };
        let file = std::fs::File::open(&source).map_err(|e| file_error(&source, &e))?;
        connection
            .signed(|api, t| api.import_vault(t, file.into(), None))
            .map(Some)
    });
    super::then_sync(&app, &server, false, result)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    /// A reader that gives `good` and then fails, as an answer cut short.
    struct CutShort(Vec<u8>);

    impl Read for CutShort {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                return Err(std::io::Error::other("connection reset"));
            }
            let n = buf.len().min(self.0.len());
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0.drain(..n);
            Ok(n)
        }
    }

    /// R-3.8.24: an export cut short leaves no file under the archive's name, and nothing beside
    /// it; a whole one replaces what was there.
    #[test]
    fn r_3_8_24_an_export_cut_short_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Team.allmend-history.jsonl");
        let refused = save(&mut CutShort(b"{\"header\":".to_vec()), &target).unwrap_err();
        assert_eq!(refused.code, "unavailable");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

        std::fs::write(&target, "old").unwrap();
        save(&mut &b"line 1\nline 2\n"[..], &target).unwrap();
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "line 1\nline 2\n"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        // A folder that can't be written says so as this computer's trouble.
        let missing = dir.path().join("gone").join("a.jsonl");
        let refused = save(&mut &b"x"[..], &missing).unwrap_err();
        assert_eq!(refused.code, "vaultIo");
    }

    /// R-3.8.22: a server's address is taken as it is, with nothing asked; text that is no
    /// address, email or domain is refused as an address; plain `http` to another computer as
    /// such.
    #[test]
    fn r_3_8_22_an_address_needs_no_lookup() {
        assert_eq!(
            find(" https://sync.example.org/ ").unwrap(),
            "https://sync.example.org"
        );
        let plain = find("http://sync.example.org").unwrap_err();
        assert_eq!(
            (plain.code, plain.field.as_deref()),
            ("plainHttp", Some("server"))
        );
        for text in ["", "not an address", "ftp://example.org", "@example.org"] {
            let refused = find(text).unwrap_err();
            assert_eq!(
                (refused.code, refused.field.as_deref()),
                ("invalidAddress", Some("server")),
                "{text:?}"
            );
        }
    }

    /// R-3.8.22, R-3.4.33: a domain whose certificate the OS doesn't trust is refused as a
    /// certificate on the server field, with nothing to accept: a domain's certificate is never
    /// accepted, only a server's.
    #[test]
    fn r_3_8_22_a_domain_s_untrusted_certificate_is_never_offered() {
        let proxy = test_support::TlsProxy::start("127.0.0.1:9", "self-signed");
        let at = std::net::SocketAddr::from(([127, 0, 0, 1], proxy.port));
        for text in ["ann@sync.example.test", "sync.example.test"] {
            let refused = find_resolving(text, Some(("sync.example.test", at))).unwrap_err();
            assert_eq!(
                (refused.code, refused.field.as_deref()),
                ("certificate", Some("server")),
                "{text}: {}",
                refused.message
            );
            assert!(refused.certificate.is_none(), "{text}");
        }
    }
}
