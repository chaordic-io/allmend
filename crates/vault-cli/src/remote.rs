// SPDX-License-Identifier: AGPL-3.0-or-later
//! The server side of the CLI: login, remotes, clone, sync, watch and agent tokens
//! (R-3.3.61 to R-3.3.66).
//!
//! The device token from `allmend login` goes to the OS keychain (service `allmend`, account the
//! server URL). Where there is none (a headless Linux box, a container, or `ALLMEND_KEYRING=off`),
//! it goes to the user's credentials file, readable only by the user, with a warning:
//! `$XDG_CONFIG_HOME/allmend/credentials`, else `%APPDATA%\allmend\credentials` on Windows, else
//! `~/.config/allmend/credentials`. Never into a vault folder, where agents work (decision
//! 2026-11-29-wayland-gets-allmend-add-gui-and-the-cli-token-leaves-the-va): a
//! `.allmend/local/credentials` an earlier version wrote there is deleted unread on first use, as
//! agents can plant one (decision 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-). A
//! vault's remote is `.allmend/local/remote.json`: per device, never synced.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::paths::VaultPath;
use vault_core::sync::wire::{DeviceId, VaultId};
use vault_core::sync::{
    HttpTransport, RunnerOptions, SyncClient, SyncOptions, SyncReport, SyncRunner, SyncTransport,
};
use vault_core::vault::{
    CONFIG_PATH, Fs, LOCAL_DIR, Vault, VaultConfig, VaultEnv, WatchEvent, WatchOptions, Watcher,
};

use crate::cli::{Command, RemoteCommand, TokenCommand};
use crate::commands::{Failure, fail, find_root};

/// The keychain service name.
const SERVICE: &str = "allmend";

/// Exit code: the server cannot be reached or refused the request (R-3.3.53).
pub const EXIT_SERVER: u8 = 6;

/// What `allmend login` keeps for one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    /// The device token (a bearer token).
    pub token: String,
    /// The device id the server gave this login.
    pub device_id: String,
    /// The device's name.
    pub device_name: String,
}

/// A vault's remote: the server and the vault id there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    /// The server's base URL, without a trailing `/`.
    pub server: String,
    /// The vault's id on the server.
    pub vault_id: String,
}

fn remote_file(root: &Path) -> PathBuf {
    local_file(root, "remote.json")
}

/// The server URL in canonical form: `http(s)://…` without a trailing `/`.
fn server_url(s: &str) -> Result<String, Failure> {
    let s = s.trim().trim_end_matches('/');
    if (s.starts_with("https://") || s.starts_with("http://")) && s.len() > "http://".len() {
        Ok(s.to_owned())
    } else {
        Err(fail(
            1,
            format!("`{s}` is not a server URL (http:// or https://)"),
        ))
    }
}

/// Splits `<server>/<vault-id>` at its last `/`.
fn split_remote(s: &str) -> Result<Remote, Failure> {
    let s = s.trim().trim_end_matches('/');
    let (server, id) = s
        .rsplit_once('/')
        .ok_or_else(|| fail(1, format!("`{s}` is not <server>/<vault-id>")))?;
    id.parse::<VaultId>()
        .map_err(|_| fail(1, format!("`{id}` is not a vault id")))?;
    Ok(Remote {
        server: server_url(server)?,
        vault_id: id.to_owned(),
    })
}

fn keyring_enabled() -> bool {
    std::env::var("ALLMEND_KEYRING").map_or(true, |v| v != "off")
}

/// The user's credentials file (R-3.3.61), from the environment variables `var` gives:
/// `$XDG_CONFIG_HOME/allmend/credentials`, else (on `windows`) `%APPDATA%\allmend\credentials`,
/// else `$HOME/.config/allmend/credentials`; `None` without any of them. An empty variable counts
/// as unset.
fn user_credentials_file_in(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    windows: bool,
) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = set("XDG_CONFIG_HOME")
        .or_else(|| if windows { set("APPDATA") } else { None })
        .or_else(|| set("HOME").map(|h| h.join(".config")))?;
    Some(base.join("allmend").join("credentials"))
}

fn user_credentials_file() -> Option<PathBuf> {
    user_credentials_file_in(|name| std::env::var_os(name), cfg!(windows))
}

/// Where an earlier version kept the token inside a vault (deleted by [`remove_old_vault_login`]).
fn old_vault_credentials_file(root: &Path) -> PathBuf {
    local_file(root, "credentials")
}

/// `name` in the vault's local folder ([`LOCAL_DIR`]), joined part by part so the path is
/// written with the system's separator: on Windows `root.join(".allmend/local")` printed as
/// `…\.allmend/local\credentials` in the messages that name it.
fn local_file(root: &Path, name: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(LOCAL_DIR.split('/'));
    path.push(name);
    path
}

fn read_file(path: &Path) -> BTreeMap<String, Credentials> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Writes the credentials file readable and writable by its owner only (R-3.3.61): mode 0600 on
/// Unix, an access list with only the current user on Windows. The file is restricted before
/// the token is written into it; if that fails, nothing is written.
fn write_file(path: &Path, all: &BTreeMap<String, Credentials>) -> Result<(), Failure> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(all).unwrap_or_default();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(windows)]
    owner_only(path)?;
    f.set_len(0)?;
    f.write_all(text.as_bytes())?;
    Ok(())
}

/// The groups a new file can carry as explicit entries of its own (from the process's default
/// access list, not inherited from the folder, so `/inheritance:r` leaves them): SYSTEM,
/// Administrators, Users, Authenticated Users and Everyone, named by their well-known SIDs so the
/// removal works in every Windows language. On GitHub's windows-2025 image a new file in the temp
/// folder got SYSTEM and Administrators that way (2026-12-04).
#[cfg(windows)]
const OTHERS: [&str; 5] = [
    "*S-1-5-18",
    "*S-1-5-32-544",
    "*S-1-5-32-545",
    "*S-1-5-11",
    "*S-1-1-0",
];

/// Gives the current user, and no one else, access to `path` on Windows (R-3.3.61): `icacls`
/// removes the inherited entries and grants the user full control, then removes the entries of
/// the well-known groups a new file is given explicitly ([`OTHERS`]), then saves the access list
/// and [`read_back`] checks it. The user is named by their SID (from `whoami /user`) throughout:
/// a name printed by `icacls` or `whoami` is in the console's OEM code page, which garbles
/// non-ASCII names, and a bare name matches a same-named account of another domain.
#[cfg(windows)]
fn owner_only(path: &Path) -> Result<(), Failure> {
    let run = |program: &str, args: &[std::ffi::OsString]| {
        std::process::Command::new(program)
            .args(args)
            .output()
            .map_err(|e| {
                fail(
                    1,
                    format!("cannot restrict the credentials file: {program}: {e}"),
                )
            })
    };
    let refused = |stderr: &[u8]| {
        fail(
            1,
            format!(
                "cannot restrict {} to the current user: {}",
                path.display(),
                String::from_utf8_lossy(stderr).trim()
            ),
        )
    };
    let who = run(
        "whoami",
        &["/user".into(), "/fo".into(), "csv".into(), "/nh".into()],
    )?;
    let sid = sid_from_whoami(&who.stdout)
        .filter(|_| who.status.success())
        .ok_or_else(|| refused(&who.stderr))?;
    let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
    let names = sddl_names(&sid, &who.stdout, &computer);
    let grant = [
        path.into(),
        "/inheritance:r".into(),
        "/grant:r".into(),
        format!("*{sid}:F").into(),
    ];
    let remove = std::iter::once(path.into())
        .chain(std::iter::once("/remove:g".into()))
        .chain(OTHERS.iter().map(Into::into))
        .collect::<Vec<std::ffi::OsString>>();
    for args in [Vec::from(grant), remove] {
        let out = run("icacls", &args)?;
        if !out.status.success() {
            return Err(refused(&out.stderr));
        }
    }
    // Read back: any entry left that is not the user's (a group outside OTHERS, a logon-session
    // SID, a folder's own explicit entry), or a list that cannot be read, is an error before
    // anything is written, never a token others can read (security review, 2026-12-04).
    let saved = std::env::temp_dir().join(format!("allmend-acl-{}", std::process::id()));
    let _ = std::fs::remove_file(&saved); // A stale file from an earlier process with this id.
    let out = run(
        "icacls",
        &[path.into(), "/save".into(), saved.clone().into()],
    );
    let bytes = std::fs::read(&saved).unwrap_or_default();
    let _ = std::fs::remove_file(&saved); // Best effort: the saved list holds no secret.
    let out = out?;
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    read_back(out.status.success(), &out.stderr, &bytes, &names).map_err(|reason| {
        fail(
            1,
            format!(
                "cannot restrict {} to the current user: {reason}",
                path.display()
            ),
        )
    })
}

/// The current user's SID from `whoami /user /fo csv /nh` (`"host\name","S-1-5-21-…"`): the
/// last field of the last line, which is ASCII whatever code page the name is printed in. `None`
/// when the output holds no SID.
#[cfg(any(windows, test))]
fn sid_from_whoami(stdout: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stdout);
    let line = text.lines().rev().find(|l| !l.trim().is_empty())?;
    let sid = line.rsplit(',').next()?.trim().trim_matches('"');
    let valid = sid.strip_prefix("S-1-").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .split('-')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    });
    valid.then(|| sid.to_owned())
}

/// The names the user's own entry can carry in the SDDL `icacls /save` writes (R-3.3.61): their
/// SID, and for this computer's own Administrator (RID 500) or Guest (RID 501) the alias SDDL
/// writes instead (`LA`, `LG`; GitHub's Windows runners run as that Administrator, 2026-12-08).
/// The alias stands for this computer's account only, so it is taken only when `whoami` names
/// this computer (`computer`, from `COMPUTERNAME`) as the account's domain: the Administrator of
/// a domain has the same RID but is another account. A name `whoami` garbled in the console's
/// code page never matches, which refuses rather than passes.
#[cfg(any(windows, test))]
fn sddl_names(sid: &str, whoami: &[u8], computer: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(whoami);
    let domain = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .and_then(|l| l.trim().strip_prefix('"'))
        .and_then(|l| l.split_once('\\'))
        .map(|(domain, _)| domain);
    let local = !computer.is_empty() && domain.is_some_and(|d| d.eq_ignore_ascii_case(computer));
    let alias = match sid.rsplit_once('-') {
        Some((head, "500")) if local && head.starts_with("S-1-5-21-") => Some("LA"),
        Some((head, "501")) if local && head.starts_with("S-1-5-21-") => Some("LG"),
        _ => None,
    };
    std::iter::once(sid.to_owned())
        .chain(alias.map(str::to_owned))
        .collect()
}

/// Checks the access list `icacls <path> /save` wrote (R-3.3.61): the call succeeded, the saved
/// file (UTF-16LE, a line with the file name, then its SDDL) has a DACL, and that DACL holds the
/// user's own full control (`A`, no flags, `FA`, one of `names` from [`sddl_names`]) and no other
/// entry, whether an allow or a deny, inherited or not. The error names the reason: the call's stderr, an unreadable list,
/// no entry for the user, or the other entries.
#[cfg(any(windows, test))]
fn read_back(success: bool, stderr: &[u8], saved: &[u8], names: &[&str]) -> Result<(), String> {
    if !success {
        return Err(String::from_utf8_lossy(stderr).trim().to_owned());
    }
    let unreadable = || "cannot read back the access list".to_owned();
    let units: Vec<u16> = saved
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let text = String::from_utf16(&units).map_err(|_| unreadable())?;
    // The SDDL follows the file name, which may hold a `D:` of its own (a drive).
    let aces = text
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}').trim())
        .rfind(|l| !l.is_empty())
        .and_then(dacl_entries)
        .ok_or_else(unreadable)?;
    let own = |ace: &str| {
        let fields: Vec<&str> = ace.split(';').collect();
        matches!(
            fields.as_slice(),
            ["A", "", rights, "", "", who]
                if (rights.eq_ignore_ascii_case("FA") || rights.eq_ignore_ascii_case("0x1f01ff"))
                    && names.iter().any(|n| who.eq_ignore_ascii_case(n))
        )
    };
    let others: Vec<String> = aces
        .iter()
        .filter(|a| !own(a))
        .map(|a| format!("({a})"))
        .collect();
    if !others.is_empty() {
        Err(format!("others still have access ({})", others.join(", ")))
    } else if aces.iter().any(|a| own(a)) {
        Ok(())
    } else {
        Err("the access list has no entry for the current user".to_owned())
    }
}

/// The entries of the DACL in an SDDL string (`O:…G:…D:PAI(A;;FA;;;S-1-…)(…)S:…`), without
/// their parentheses; `None` when the string has no DACL or its entries are not closed.
#[cfg(any(windows, test))]
fn dacl_entries(sddl: &str) -> Option<Vec<&str>> {
    let start = sddl.find("D:")? + 2;
    let mut rest = &sddl[start..];
    rest = &rest[rest.find(['(', 'S']).unwrap_or(rest.len())..];
    let mut aces = Vec::new();
    while let Some(inner) = rest.strip_prefix('(') {
        let end = inner.find(')')?;
        aces.push(&inner[..end]);
        rest = &inner[end + 1..];
    }
    Some(aces)
}

/// Where [`store_credentials`] put a login.
enum Stored {
    /// The OS keychain.
    Keychain,
    /// The user's credentials file (no keychain).
    File(PathBuf),
}

impl std::fmt::Display for Stored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Keychain => f.write_str("the OS keychain"),
            Self::File(path) => write!(f, "{}", path.display()),
        }
    }
}

/// Stores credentials for `server` (R-3.3.61): the keychain, else the user's credentials file,
/// never a vault folder.
fn store_credentials(server: &str, creds: &Credentials) -> Result<Stored, Failure> {
    let text = serde_json::to_string(creds).unwrap_or_default();
    if keyring_enabled()
        && let Ok(entry) = keyring::Entry::new(SERVICE, server)
        && entry.set_password(&text).is_ok()
    {
        return Ok(Stored::Keychain);
    }
    let path = user_credentials_file().ok_or_else(|| {
        fail(
            1,
            "no place to keep the token: no keychain and no home folder",
        )
    })?;
    let mut all = read_file(&path);
    all.insert(server.to_owned(), creds.clone());
    write_file(&path, &all)?;
    Ok(Stored::File(path))
}

/// Stores credentials for `server` (R-3.3.61), with a warning on stderr when there is no
/// keychain. Returns where they went.
fn save_credentials(server: &str, creds: &Credentials) -> Result<String, Failure> {
    let stored = store_credentials(server, creds)?;
    if let Stored::File(path) = &stored {
        let _ = writeln!(
            std::io::stderr(),
            "warning: no OS keychain is available; the token is in {} (readable only by you)",
            path.display()
        );
    }
    Ok(stored.to_string())
}

/// The stored credentials for `server`: the keychain, then the user's file.
fn stored_credentials(server: &str) -> Option<Credentials> {
    if keyring_enabled()
        && let Ok(entry) = keyring::Entry::new(SERVICE, server)
        && let Ok(text) = entry.get_password()
        && let Ok(creds) = serde_json::from_str(&text)
    {
        return Some(creds);
    }
    user_credentials_file().and_then(|p| read_file(&p).remove(server))
}

/// Deletes a login an earlier version kept inside the vault at `root` (`.allmend/local/credentials`)
/// without reading it (R-3.3.61, decision
/// 2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-): agents working in
/// the vault can write that file as well as read it, so a token in it may be one an agent planted
/// for an account it controls, and importing it would send every later sync of the user's vaults
/// there. Says so on stderr in one `note:` line; a file that cannot be deleted is a warning, and
/// the command still runs. Returns what happened; nothing happens when it is not there, or is gone
/// by the time it is deleted (another `allmend` process deleted it).
fn remove_old_vault_login(root: &Path) -> OldVaultLogin {
    let old = old_vault_credentials_file(root);
    // Not followed: a link planted there is removed itself, never its target.
    if std::fs::symlink_metadata(&old).map_or(true, |m| m.is_dir()) {
        return OldVaultLogin::Absent;
    }
    let mut err = std::io::stderr();
    match std::fs::remove_file(&old) {
        Ok(()) => {
            let _ = writeln!(
                err,
                "note: removed an old sync login from the vault folder ({}) for safety: agents \
                 working there can read and replace it; logins are kept outside the vault folder",
                old.display()
            );
            OldVaultLogin::Removed
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => OldVaultLogin::Absent,
        Err(e) => {
            let _ = writeln!(
                err,
                "warning: cannot remove an old sync login from the vault folder ({}): {e}; it is \
                 not used; delete the file",
                old.display()
            );
            OldVaultLogin::NotRemoved
        }
    }
}

/// What [`remove_old_vault_login`] found and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OldVaultLogin {
    /// None there (or a directory, or gone meanwhile).
    Absent,
    /// One was there and is deleted.
    Removed,
    /// One is there and could not be deleted (it is still not used).
    NotRemoved,
}

/// The credentials for `server` (R-3.3.61): the keychain, then the user's file. With a vault in
/// scope, a login an earlier version kept inside it is deleted first, never used
/// ([`remove_old_vault_login`]); without a stored login the failure then says why.
fn load_credentials(server: &str, vault_root: Option<&Path>) -> Result<Credentials, Failure> {
    let old = vault_root.map_or(OldVaultLogin::Absent, remove_old_vault_login);
    stored_credentials(server).ok_or_else(|| {
        let message = match old {
            OldVaultLogin::Removed => format!(
                "not logged in to {server}: the old sync login in the vault folder was removed \
                 for safety and is not used; run `allmend login {server}` once"
            ),
            OldVaultLogin::NotRemoved => format!(
                "not logged in to {server}: the old sync login in the vault folder is not used \
                 for safety; delete it and run `allmend login {server}` once"
            ),
            OldVaultLogin::Absent => {
                format!("not logged in to {server}; run `allmend login {server}`")
            }
        };
        fail(1, message)
    })
}

fn http() -> Result<reqwest::blocking::Client, Failure> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| fail(EXIT_SERVER, e.to_string()))
}

/// A JSON request to the server; a non-success answer is a failure with the server's message.
fn request(
    method: reqwest::Method,
    url: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Result<Value, Failure> {
    let mut req = http()?.request(method, url);
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    if let Some(b) = body {
        req = req.json(b);
    }
    let response = req
        .send()
        .map_err(|e| fail(EXIT_SERVER, format!("cannot reach the server: {e}")))?;
    let status = response.status();
    let body: Value = response.json().unwrap_or(Value::Null);
    if status.is_success() {
        Ok(body)
    } else {
        let message = body["error"]["message"]
            .as_str()
            .or_else(|| body["message"].as_str())
            .unwrap_or("")
            .to_owned();
        let exit = if status.is_client_error() {
            1
        } else {
            EXIT_SERVER
        };
        Err(fail(
            exit,
            format!("the server answered {status}: {message}"),
        ))
    }
}

/// The vault folder for a command that needs a vault (R-3.3.54): exit code 3 if it is none.
fn vault_root(given: Option<&Path>) -> Result<PathBuf, Failure> {
    let root = find_root(given)?;
    if root.join(CONFIG_PATH).is_file() {
        Ok(root)
    } else {
        Err(fail(
            3,
            format!(
                "{} is not a vault (no `{CONFIG_PATH}`); run `allmend init`",
                root.display()
            ),
        ))
    }
}

/// Runs a server command (R-3.3.61 to R-3.3.66).
///
/// # Errors
/// A [`Failure`] with its message and exit code.
pub fn run(
    command: Command,
    given: Option<&Path>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    match command {
        Command::Login {
            server,
            email,
            device_name,
        } => {
            let root = find_root(given).ok();
            login(&server, email, device_name, root.as_deref(), json, out)
        }
        Command::Clone { remote: spec, path } => clone(&spec, path, json, out),
        Command::Remote {
            command: RemoteCommand::Add { remote: spec },
        } => remote_add(&vault_root(given)?, &spec, json, out),
        Command::Sync => sync(&vault_root(given)?, json, out),
        Command::Watch { actor } => watch(&vault_root(given)?, actor.as_deref(), out),
        Command::Token {
            command:
                TokenCommand::Create {
                    name,
                    role,
                    vault_ids,
                },
        } => token_create(&vault_root(given)?, &name, &role, vault_ids, json, out),
        _ => Err(fail(2, "not a server command")),
    }
}

/// The machine's host name (R-3.3.61: the default device name), from the operating system.
fn host_name() -> Option<String> {
    vault_core::vault::device::host_name()
}

/// The password for `allmend login` (R-3.3.61): typed at a prompt with echo off when stdin is a
/// terminal (on Linux, macOS and Windows), else the first line of stdin.
fn read_password() -> Result<String, Failure> {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() {
        return Ok(rpassword::prompt_password("Password: ")?);
    }
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\n', '\r']).to_owned())
}

/// `allmend login <server>` (R-3.3.61): `--email` (or `ALLMEND_EMAIL`) and the password from
/// `ALLMEND_PASSWORD`, a prompt that does not echo on a terminal, or the first line of stdin.
pub fn login(
    server: &str,
    email: Option<String>,
    device_name: Option<String>,
    vault_root: Option<&Path>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let server = server_url(server)?;
    let email = email
        .or_else(|| std::env::var("ALLMEND_EMAIL").ok())
        .ok_or_else(|| fail(2, "give --email (or ALLMEND_EMAIL)"))?;
    let password = match std::env::var("ALLMEND_PASSWORD") {
        Ok(p) => p,
        Err(_) => read_password()?,
    };
    let device_name = device_name
        .filter(|n| !n.trim().is_empty())
        .or_else(host_name)
        .unwrap_or_else(|| "allmend".to_owned());
    let body = json!({ "email": email, "password": password, "device_name": device_name });
    let v = request(
        reqwest::Method::POST,
        &format!("{server}/auth/login"),
        None,
        Some(&body),
    )?;
    let creds = Credentials {
        token: v["token"]
            .as_str()
            .ok_or_else(|| fail(EXIT_SERVER, "the server sent no token"))?
            .to_owned(),
        device_id: v["device"]["id"].as_str().unwrap_or_default().to_owned(),
        device_name,
    };
    // A login an earlier version kept inside the vault is deleted unread; this one never goes in.
    if let Some(root) = vault_root {
        remove_old_vault_login(root);
    }
    let place = save_credentials(&server, &creds)?;
    let v = json!({ "server": server, "device_id": creds.device_id, "stored_in": place });
    crate::commands::print(out, json, &v, |v| {
        format!(
            "Logged in to {} as device {} (token in {})\n",
            v["server"].as_str().unwrap_or(""),
            v["device_id"].as_str().unwrap_or(""),
            v["stored_in"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

fn read_remote(root: &Path) -> Result<Remote, Failure> {
    find_remote(root)?.ok_or_else(|| {
        fail(
            1,
            "this vault has no remote; run `allmend remote add <server>/<vault-id>`",
        )
    })
}

/// The vault's remote, `None` when it has none; a remote file that exists but cannot be read
/// is exit 3.
fn find_remote(root: &Path) -> Result<Option<Remote>, Failure> {
    let unreadable = |e: &dyn std::fmt::Display| {
        fail(3, format!("`{LOCAL_DIR}/remote.json` cannot be read: {e}"))
    };
    let text = match std::fs::read_to_string(remote_file(root)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(unreadable(&e)),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| unreadable(&e))
}

fn write_remote(root: &Path, remote: &Remote) -> Result<(), Failure> {
    let path = remote_file(root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(
        path,
        serde_json::to_string_pretty(remote).unwrap_or_default(),
    )?;
    Ok(())
}

/// `allmend remote add <server>/<vault-id>` (R-3.3.62).
pub fn remote_add(root: &Path, spec: &str, json: bool, out: &mut dyn Write) -> Result<u8, Failure> {
    let remote = split_remote(spec)?;
    if let Ok(existing) = read_remote(root) {
        return Err(fail(
            1,
            format!(
                "this vault already syncs with {}/{}",
                existing.server, existing.vault_id
            ),
        ));
    }
    write_remote(root, &remote)?;
    let v = to_value(&remote);
    crate::commands::print(out, json, &v, |v| {
        format!(
            "Remote set to {}/{}\n",
            v["server"].as_str().unwrap_or(""),
            v["vault_id"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

fn to_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

fn transport(remote: &Remote, creds: &Credentials) -> Result<Arc<HttpTransport>, Failure> {
    let id: VaultId = remote
        .vault_id
        .parse()
        .map_err(|_| fail(1, "the remote's vault id is not valid"))?;
    Ok(Arc::new(
        HttpTransport::new(&remote.server, &id, &creds.token)
            .map_err(|e| fail(EXIT_SERVER, e.to_string()))?,
    ))
}

fn client(
    vault: Vault,
    transport: Arc<HttpTransport>,
    creds: &Credentials,
) -> Result<SyncClient, Failure> {
    let device: DeviceId = creds.device_id.parse().map_err(|_| {
        fail(
            1,
            "the stored device id is not valid; run `allmend login` again",
        )
    })?;
    Ok(SyncClient::new(
        vault,
        transport,
        SyncOptions::new(device, creds.device_name.clone()),
    ))
}

fn env() -> Result<VaultEnv, Failure> {
    VaultEnv::system().map_err(|e| fail(3, e.to_string()))
}

fn report_json(r: &SyncReport) -> Value {
    json!({
        "rev": r.rev.to_string(),
        "updated": r.updated.iter().map(VaultPath::as_str).collect::<Vec<_>>(),
        "merged": r.merged.iter().map(|m| json!({ "path": m.path, "conflicts": m.conflicts })).collect::<Vec<_>>(),
        "pushed": r.pushed.len(),
        "skipped": r.skipped,
        "too_large": r.too_large,
    })
}

fn report_text(v: &Value) -> String {
    use std::fmt::Write as _;
    let mut out = format!(
        "Synced at rev {}: {} file(s) updated, {} merged, {} push(es)\n",
        v["rev"].as_str().unwrap_or(""),
        v["updated"].as_array().map_or(0, Vec::len),
        v["merged"].as_array().map_or(0, Vec::len),
        v["pushed"]
    );
    // R-3.3.64, R-3.4.22: every file left out is named, with what makes it sync again.
    let paths = |key: &str| -> Vec<&str> {
        v[key]
            .as_array()
            .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect())
    };
    let too_large = paths("too_large");
    for path in &too_large {
        let _ = writeln!(
            out,
            "Not synced: {path} is too large for the server; make it smaller to sync it"
        );
    }
    for path in paths("skipped")
        .into_iter()
        .filter(|p| !too_large.contains(p))
    {
        let _ = writeln!(
            out,
            "Not synced: {path} has a name the server or another device cannot use; rename it to sync it"
        );
    }
    out
}

/// A transport failure as an exit (R-3.3.53): 6 for a server that cannot be reached or failed
/// (offline, an answer that makes no sense, a 5xx), 1 for one that refused the request (a token
/// it no longer accepts, no access, any other 4xx).
fn transport_failure(e: &vault_core::sync::TransportError) -> Failure {
    use vault_core::sync::TransportError as T;
    match e {
        T::Offline(_) | T::Protocol(_) => fail(EXIT_SERVER, e.to_string()),
        T::Server { status, .. } if *status >= 500 => fail(EXIT_SERVER, e.to_string()),
        T::Unauthorized => fail(
            1,
            format!("{e}: sign this device in again with `allmend login <server>`"),
        ),
        T::Forbidden | T::Server { .. } => fail(1, e.to_string()),
    }
}

fn sync_failure(e: &vault_core::sync::SyncError) -> Failure {
    match e {
        vault_core::sync::SyncError::Transport(t) => transport_failure(t),
        vault_core::sync::SyncError::Busy(_) => fail(4, e.to_string()),
        _ => fail(3, e.to_string()),
    }
}

/// A clone whose first sync failed (R-3.3.63): the error, then how to finish the vault that is
/// already set up at `root`.
fn unfinished_clone(mut f: Failure, root: &Path) -> Failure {
    f.message = format!(
        "{}\nthe vault is set up; run `allmend sync` in {} to finish",
        f.message,
        root.display()
    );
    f
}

/// `allmend clone <server>/<vault-id> [path]` (R-3.3.63): the server's `.allmend/config.toml` is
/// written first, exactly as stored there, so the first pull does not merge it; then one sync.
pub fn clone(
    spec: &str,
    path: Option<PathBuf>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let remote = split_remote(spec)?;
    let root = path.unwrap_or_else(|| PathBuf::from(&remote.vault_id));
    if root.exists() && std::fs::read_dir(&root)?.next().is_some() {
        return Err(fail(1, format!("{} is not empty", root.display())));
    }
    let creds = load_credentials(&remote.server, None)?;
    let transport = transport(&remote, &creds)?;
    let (_, manifest) = transport
        .manifest(None)
        .map_err(|e| transport_failure(&e))?;
    let config_path = VaultPath::new(CONFIG_PATH).map_err(|e| fail(1, e.to_string()))?;
    let config = match manifest.get(&vault_core::sync::wire::VaultPath::from_portable(
        &config_path,
    )) {
        Some(hash) => transport
            .get_blob(&hash)
            .map_err(|e| transport_failure(&e))?,
        None => VaultConfig::new(remote.vault_id.clone(), "UTC")
            .to_toml()
            .into_bytes(),
    };
    std::fs::create_dir_all(&root)?;
    let fs: Arc<dyn Fs> = Arc::new(crate::commands::native_fs(&root));
    fs.write_atomic(&config_path, &config)
        .map_err(|e| fail(3, e.to_string()))?;
    write_remote(&root, &remote)?;
    // The vault is set up from here on: a failure leaves it, and says how to finish (R-3.3.63).
    let report = Vault::open(fs, env()?)
        .map_err(|e| fail(3, e.to_string()))
        .and_then(|vault| client(vault, transport, &creds))
        .and_then(|c| c.sync().map_err(|e| sync_failure(&e)))
        .map_err(|f| unfinished_clone(f, &root))?;
    let mut v = report_json(&report);
    v["path"] = json!(root.display().to_string());
    crate::commands::print(out, json, &v, |v| {
        format!(
            "Cloned into {}\n{}",
            v["path"].as_str().unwrap_or(""),
            report_text(v)
        )
    })?;
    Ok(0)
}

fn open_client(root: &Path) -> Result<(SyncClient, Vault), Failure> {
    let remote = read_remote(root)?;
    let creds = load_credentials(&remote.server, Some(root))?;
    let vault = Vault::open(Arc::new(crate::commands::native_fs(root)), env()?)
        .map_err(|e| fail(3, e.to_string()))?;
    crate::commands::warn_compaction(&vault);
    let client = client(vault.clone(), transport(&remote, &creds)?, &creds)?;
    Ok((client, vault))
}

/// How claims in `vault`, the open vault at `root`, are confirmed (R-3.4.30): no remote,
/// locally; a remote, by its server, through a client on `vault`; a remote whose client cannot
/// be made (no login), refused with the reason, so a claim is never made locally where a
/// server must confirm it.
///
/// # Errors
/// A remote file that cannot be read (exit 3).
pub fn claim_confirm(root: &Path, vault: &Vault) -> Result<vault_mcp::Confirm, Failure> {
    let Some(remote) = find_remote(root)? else {
        return Ok(vault_mcp::Confirm::None);
    };
    let client = load_credentials(&remote.server, Some(root))
        .and_then(|creds| client(vault.clone(), transport(&remote, &creds)?, &creds));
    Ok(match client {
        Ok(client) => vault_mcp::Confirm::Server(Arc::new(client)),
        Err(e) => vault_mcp::Confirm::Unavailable(e.message),
    })
}

/// `allmend sync` (R-3.3.64): one round, pull then push.
pub fn sync(root: &Path, json: bool, out: &mut dyn Write) -> Result<u8, Failure> {
    let (client, _) = open_client(root)?;
    let report = client.sync().map_err(|e| sync_failure(&e))?;
    crate::commands::print(out, json, &report_json(&report), report_text)?;
    Ok(0)
}

/// Sets `flag` when the process gets Ctrl-C (SIGINT) or SIGTERM.
fn on_interrupt(flag: Arc<AtomicBool>) -> Result<(), Failure> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    std::thread::spawn(move || {
        rt.block_on(async {
            #[cfg(unix)]
            {
                let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    () = async { if let Some(t) = term.as_mut() { t.recv().await; } else { std::future::pending::<()>().await } } => {}
                }
            }
            #[cfg(not(unix))]
            let _ = tokio::signal::ctrl_c().await;
        });
        flag.store(true, Ordering::SeqCst);
    });
    Ok(())
}

/// `allmend watch [--as actor]` (R-3.3.65): the file watcher, attributing outside edits to the
/// actor, and, when the vault has a remote, the sync loop; until Ctrl-C.
pub fn watch(root: &Path, actor: Option<&str>, out: &mut dyn Write) -> Result<u8, Failure> {
    let actor: Actor = match actor {
        Some(a) => a
            .parse()
            .map_err(|e: vault_core::history::ActorError| fail(1, e.to_string()))?,
        None => Actor::External,
    };
    let stop = Arc::new(AtomicBool::new(false));
    on_interrupt(Arc::clone(&stop))?;
    // Only a vault without a remote is watched without syncing; a damaged remote file is an
    // error, as for `allmend sync`, not a silent end of syncing.
    let (runner, vault) = match find_remote(root)? {
        Some(_) => {
            let (client, vault) = open_client(root)?;
            (
                Some(SyncRunner::start(
                    Arc::new(client),
                    RunnerOptions::default(),
                )),
                vault,
            )
        }
        None => (None, {
            let vault = Vault::open(Arc::new(crate::commands::native_fs(root)), env()?)
                .map_err(|e| fail(3, e.to_string()))?;
            crate::commands::warn_compaction(&vault);
            vault
        }),
    };
    let options = WatchOptions {
        actor,
        ..WatchOptions::default()
    };
    let watcher = Watcher::start(vault, root, options).map_err(|e| fail(3, e.to_string()))?;
    writeln!(
        out,
        "Watching {}{}",
        root.display(),
        if runner.is_some() { " and syncing" } else { "" }
    )?;
    out.flush()?;
    while !stop.load(Ordering::SeqCst) {
        let mut busy = false;
        while let Ok(event) = watcher.events().try_recv() {
            busy = true;
            match event {
                // A file a vault wrote (this one's sync, another Allmend process) is reported
                // without a record; only changes made outside any vault are printed (R-3.3.13).
                WatchEvent::FileChanged {
                    path,
                    change: Some(change),
                    ..
                } => {
                    writeln!(out, "changed {path} ({})", change.actor)?;
                    if let Some(r) = &runner {
                        r.local_changed();
                    }
                }
                // Another sandbox check's event (R-3.3.93) is no change.
                WatchEvent::FileChanged { change: None, .. } | WatchEvent::Probe { .. } => {}
                WatchEvent::Error(message) => {
                    let _ = writeln!(std::io::stderr(), "warning: {message}");
                }
            }
        }
        if let Some(r) = &runner {
            while let Ok(round) = r.rounds().try_recv() {
                busy = true;
                match round {
                    Ok(report) => write!(out, "{}", report_text(&report_json(&report)))?,
                    Err(e) => writeln!(out, "sync: {e}")?,
                }
            }
        }
        out.flush()?;
        if !busy {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    drop(runner);
    drop(watcher);
    writeln!(out, "Stopped")?;
    Ok(0)
}

/// `allmend token create --name --role [--vault-id …]` (R-3.3.66): an agent token for this vault's
/// remote (or the given vault ids) on its server, printed once.
pub fn token_create(
    root: &Path,
    name: &str,
    role: &str,
    vault_ids: Vec<String>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    if role != "viewer" && role != "editor" {
        return Err(fail(
            1,
            format!("the role must be viewer or editor, not `{role}`"),
        ));
    }
    let remote = read_remote(root)?;
    let creds = load_credentials(&remote.server, Some(root))?;
    let ids = if vault_ids.is_empty() {
        vec![remote.vault_id.clone()]
    } else {
        vault_ids
    };
    let body = json!({ "name": name, "role": role, "vault_ids": ids });
    let v = request(
        reqwest::Method::POST,
        &format!("{}/agent-tokens", remote.server),
        Some(&creds.token),
        Some(&body),
    )?;
    crate::commands::print(out, json, &v, |v| {
        format!(
            "Created agent token {} ({role}). It is shown only once:\n{}\n",
            name,
            v["token"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_3_64_sync_output_names_every_file_left_out() {
        // R-3.3.64, R-3.4.22 (docs/decisions/2026-11-27-file-folder-clashes-are-left-out-like-case-twins.md,
        // docs/decisions/2026-11-27-a-file-too-large-for-the-server-is-skipped-and-reported.md)
        let report = SyncReport {
            skipped: vec!["Notes.md".to_owned(), "big.pdf".to_owned()],
            too_large: vec!["big.pdf".to_owned()],
            ..SyncReport::default()
        };
        let v = report_json(&report);
        assert_eq!(v["too_large"], json!(["big.pdf"]));
        let text = report_text(&v);
        assert_eq!(
            text.lines().skip(1).collect::<Vec<_>>(),
            [
                "Not synced: big.pdf is too large for the server; make it smaller to sync it",
                "Not synced: Notes.md has a name the server or another device cannot use; rename it to sync it",
            ]
        );
        assert_eq!(
            report_text(&report_json(&SyncReport::default()))
                .lines()
                .count(),
            1
        );
    }

    #[test]
    fn r_3_3_62_remote_specs() {
        // R-3.3.62
        let id = "VAULTID";
        let r = split_remote(&format!("https://sync.example.org/{id}/")).unwrap();
        assert_eq!(
            (r.server.as_str(), r.vault_id.as_str()),
            ("https://sync.example.org", id)
        );
        for bad in [
            "sync.example.org/v1",
            "https://x",
            "ftp://x/v1",
            "https:///v1",
        ] {
            assert!(split_remote(bad).is_err(), "{bad}");
        }
        assert_eq!(server_url("http://h:1/").unwrap(), "http://h:1");
    }

    /// R-3.3.61: the vault's local files are named with the system's separator.
    #[test]
    fn r_3_3_61_the_vault_s_local_files_are_written_with_the_system_s_separator() {
        // Regression (CI, Windows): `root.join(".allmend/local")` gave
        // `C:\…\.allmend/local\credentials` in the note naming the removed login.
        let sep = std::path::MAIN_SEPARATOR;
        let root = Path::new("vault");
        for (path, name) in [
            (old_vault_credentials_file(root), "credentials"),
            (remote_file(root), "remote.json"),
        ] {
            let expected = format!(
                "vault{sep}{}{sep}{name}",
                LOCAL_DIR.replace('/', &sep.to_string())
            );
            assert_eq!(path.as_os_str(), std::ffi::OsStr::new(&expected));
        }
    }

    /// R-3.3.61: the credentials file is its owner's only, on every OS.
    #[test]
    fn r_3_3_61_the_credentials_file_is_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local/credentials");
        let mut all = BTreeMap::new();
        all.insert(
            "https://sync.example.org".to_owned(),
            Credentials {
                token: "secret".to_owned(),
                device_id: "d".to_owned(),
                device_name: "n".to_owned(),
            },
        );
        write_file(&path, &all).unwrap();
        // Rewriting a longer file leaves no old bytes behind.
        all.clear();
        write_file(&path, &all).unwrap();
        assert_eq!(read_file(&path), BTreeMap::new());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        #[cfg(windows)]
        {
            // Before the fix the file kept the folder's inherited entries (`(I)`), such as
            // BUILTIN\Users or the Administrators group; and, on windows-2025 (2026-12-04),
            // explicit entries for SYSTEM and Administrators that a new file is given.
            let out = std::process::Command::new("icacls")
                .arg(&path)
                .output()
                .unwrap();
            let acl = String::from_utf8_lossy(&out.stdout);
            let user = std::env::var("USERNAME").unwrap();
            let entries: Vec<&str> = acl
                .lines()
                .map(|l| l.trim_start_matches(path.to_str().unwrap()).trim())
                .filter(|l| l.contains(":("))
                .collect();
            assert_eq!(entries.len(), 1, "{acl}");
            assert!(entries[0].contains(&user), "{acl}");
            assert!(
                entries[0].contains("(F)") && !entries[0].contains("(I)"),
                "{acl}"
            );
        }
    }

    /// The bytes `icacls <path> /save` writes for `sddl`: UTF-16LE, the file name, then the SDDL.
    fn saved_acl(sddl: &str) -> Vec<u8> {
        format!("D:\\Jürgen\\allmend\\credentials\r\n{sddl}\r\n")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    const ME: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";

    /// R-3.3.61: the read-back finds anyone but the user, as the windows-2025 runner's file
    /// carried SYSTEM and Administrators before they were removed (2026-12-04).
    #[test]
    fn r_3_3_61_the_read_back_names_everyone_but_the_user() {
        let runner = saved_acl(&format!("D:PAI(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;{ME})"));
        assert_eq!(
            read_back(true, b"", &runner, &[ME]),
            Err("others still have access ((A;;FA;;;SY), (A;;FA;;;BA))".to_owned())
        );
        let fixed = saved_acl(&format!("D:PAI(A;;FA;;;{ME})"));
        assert_eq!(read_back(true, b"", &fixed, &[ME]), Ok(()));
        assert_eq!(
            read_back(true, b"", &fixed, &[ME.to_lowercase().as_str()]),
            Ok(())
        );
        let hex = saved_acl(&format!("O:{ME}D:P(A;;0x1F01FF;;;{ME})S:AI"));
        assert_eq!(read_back(true, b"", &hex, &[ME]), Ok(()));
        // Inherited, or less than full control, or a deny is not the user's own entry.
        for ace in [
            format!("(A;ID;FA;;;{ME})"),
            format!("(A;;FR;;;{ME})"),
            format!("(D;;FA;;;{ME})"),
        ] {
            let saved = saved_acl(&format!("D:PAI{ace}(A;;FA;;;{ME})"));
            assert!(read_back(true, b"", &saved, &[ME]).is_err(), "{ace}");
        }
        // A same-named account of another domain has another SID: before the fix names were
        // compared without their domain, so `CORP\\runneradmin` passed as the user, though
        // R-3.3.61 says any other entry left is an error.
        let corp = saved_acl(&format!("D:PAI(A;;FA;;;S-1-5-21-9-9-9-1001)(A;;FA;;;{ME})"));
        assert_eq!(
            read_back(true, b"", &corp, &[ME]),
            Err("others still have access ((A;;FA;;;S-1-5-21-9-9-9-1001))".to_owned())
        );
    }

    /// R-3.3.61: on GitHub's Windows runner, which runs as the computer's own Administrator,
    /// `icacls /save` wrote the user's own entry as `LA`, SDDL's alias for that account, and
    /// before the fix the read-back refused it as someone else's (2026-12-08). The alias counts
    /// only for this computer's Administrator (RID 500) or Guest (RID 501), never for a domain's.
    #[test]
    fn r_3_3_61_the_computer_s_own_administrator_is_known_by_sddl_s_alias() {
        const ADMIN: &str = "S-1-5-21-1004336348-1177238915-682003330-500";
        let runner =
            b"\"runnervm1\\runneradmin\",\"S-1-5-21-1004336348-1177238915-682003330-500\"\r\n";
        let names = sddl_names(ADMIN, runner, "RUNNERVM1");
        assert_eq!(names, [ADMIN, "LA"]);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let saved = saved_acl("D:PAI(A;;FA;;;LA)");
        assert_eq!(read_back(true, b"", &saved, &names), Ok(()));
        // Before the fix: the SID alone did not match the alias.
        assert_eq!(
            read_back(true, b"", &saved, &[ADMIN]),
            Err("others still have access ((A;;FA;;;LA))".to_owned())
        );
        let guest = "S-1-5-21-1-2-3-501";
        let whoami = format!("\"PC\\Guest\",\"{guest}\"\r\n");
        assert_eq!(sddl_names(guest, whoami.as_bytes(), "pc"), [guest, "LG"]);
        // A domain's Administrator, an ordinary user, an unknown computer, a garbled name or a
        // well-known SID ending in 500 get no alias, so a computer's LA entry stays someone else's.
        let domain = format!("\"CORP\\Administrator\",\"{ADMIN}\"\r\n");
        let user = format!("\"RUNNERVM1\\me\",\"{ME}\"\r\n");
        for (sid, whoami, computer) in [
            (ADMIN, domain.as_bytes(), "RUNNERVM1"),
            (ME, user.as_bytes(), "RUNNERVM1"),
            (ADMIN, &runner[..], ""),
            (ADMIN, b"\"R\x81\\a\",\"S-1-5-21-1-2-3-500\"", "R\u{fc}"),
            ("S-1-5-32-500", b"\"PC\\x\",\"S-1-5-32-500\"", "PC"),
            (ADMIN, b"garbage", "RUNNERVM1"),
        ] {
            assert_eq!(sddl_names(sid, whoami, computer), [sid], "{computer}");
            let names = sddl_names(sid, whoami, computer);
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            assert!(read_back(true, b"", &saved, &names).is_err(), "{sid}");
        }
    }

    /// R-3.3.61: a read-back that cannot read the list fails, never passes as owner-only. Before
    /// the fix a failed `icacls <path>` printed no entry, and no entry counted as no one else.
    #[test]
    fn r_3_3_61_a_read_back_that_cannot_read_the_list_fails() {
        let fixed = saved_acl(&format!("D:PAI(A;;FA;;;{ME})"));
        assert_eq!(
            read_back(false, b"Access is denied.\r\n", &fixed, &[ME]),
            Err("Access is denied.".to_owned())
        );
        let unreadable = Err("cannot read back the access list".to_owned());
        assert_eq!(read_back(true, b"", b"", &[ME]), unreadable);
        assert_eq!(
            read_back(true, b"", &[0x00, 0xd8, 0x41, 0x00], &[ME]),
            unreadable
        );
        assert_eq!(
            read_back(true, b"", &saved_acl("O:BAG:SY"), &[ME]),
            unreadable
        );
        assert_eq!(
            read_back(true, b"", &saved_acl("D:PAI(A;;FA;;;SY"), &[ME]),
            unreadable
        );
        let nobody = Err("the access list has no entry for the current user".to_owned());
        assert_eq!(read_back(true, b"", &saved_acl("D:PAI"), &[ME]), nobody);
        assert_eq!(
            read_back(true, b"", &saved_acl("D:NO_ACCESS_CONTROL"), &[ME]),
            nobody
        );
    }

    /// R-3.3.61: the user's SID comes from `whoami /user /fo csv /nh` whatever the code page of
    /// the name: `Jürgen` in CP850 (0x81) is not UTF-8, and before the fix the user's own entry,
    /// matched by that name, was reported as someone else's.
    #[test]
    fn r_3_3_61_the_user_is_known_by_their_sid_whatever_their_name() {
        let mut out = b"\"DESKTOP-1\\J".to_vec();
        out.extend([0x81]);
        out.extend(format!("rgen\",\"{ME}\"\r\n").as_bytes());
        assert_eq!(sid_from_whoami(&out).as_deref(), Some(ME));
        let saved = saved_acl(&format!("D:PAI(A;;FA;;;{ME})"));
        assert_eq!(
            read_back(
                true,
                b"",
                &saved,
                &[sid_from_whoami(&out).unwrap().as_str()]
            ),
            Ok(())
        );
        for bad in [
            "",
            "\"a\",\"b\"",
            "\"a\",\"S-1-\"",
            "\"a\",\"S-1-5--1\"",
            "\"a\",\"S-1-5-x\"",
        ] {
            assert_eq!(sid_from_whoami(bad.as_bytes()), None, "{bad}");
        }
    }

    proptest::proptest! {
        /// R-3.3.61: whatever entries the DACL holds, the read-back passes only when the user's
        /// own full control is among them and nothing else is; and never when `icacls` failed.
        #[test]
        fn r_3_3_61_the_read_back_passes_only_the_user(
            picks in proptest::collection::vec(0..6usize, 0..6),
        ) {
            let entries = [
                format!("(A;;FA;;;{ME})"),
                format!("(A;ID;FA;;;{ME})"),
                format!("(A;;FR;;;{ME})"),
                "(A;;FA;;;SY)".to_owned(),
                "(D;;FA;;;WD)".to_owned(),
                format!("(A;;FA;;;{ME}-5)"),
            ];
            let dacl: String = picks.iter().map(|&i| entries[i].as_str()).collect();
            let saved = saved_acl(&format!("D:PAI{dacl}"));
            let only_mine = !picks.is_empty() && picks.iter().all(|&i| i == 0);
            proptest::prop_assert_eq!(read_back(true, b"", &saved, &[ME]).is_ok(), only_mine);
            proptest::prop_assert!(read_back(false, b"", &saved, &[ME]).is_err());
        }
    }

    /// R-3.3.61: the user's credentials file, from `XDG_CONFIG_HOME`, then `APPDATA` on Windows,
    /// then `HOME`; an empty variable counts as unset. Before the token left the vault, a Windows
    /// machine without `HOME` had no user file and the vault's file stood in for it.
    #[test]
    fn r_3_3_61_the_user_credentials_file_comes_from_the_environment() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| std::ffi::OsString::from(v))
            }
        };
        let file = |base: &str| Some(Path::new(base).join("allmend").join("credentials"));
        let all: &[(&str, &str)] = &[
            ("XDG_CONFIG_HOME", "/x"),
            ("APPDATA", "/app"),
            ("HOME", "/h"),
        ];
        assert_eq!(user_credentials_file_in(env(all), true), file("/x"));
        assert_eq!(user_credentials_file_in(env(all), false), file("/x"));
        let no_xdg: &[(&str, &str)] =
            &[("XDG_CONFIG_HOME", ""), ("APPDATA", "/app"), ("HOME", "/h")];
        assert_eq!(user_credentials_file_in(env(no_xdg), true), file("/app"));
        assert_eq!(
            user_credentials_file_in(env(no_xdg), false),
            Some(
                Path::new("/h")
                    .join(".config")
                    .join("allmend")
                    .join("credentials")
            )
        );
        let only_appdata: &[(&str, &str)] = &[("APPDATA", "/app")];
        assert_eq!(
            user_credentials_file_in(env(only_appdata), true),
            file("/app")
        );
        assert_eq!(user_credentials_file_in(env(only_appdata), false), None);
        assert_eq!(user_credentials_file_in(env(&[]), true), None);
    }

    #[test]
    fn r_3_3_63_a_failed_first_sync_says_how_to_finish() {
        // R-3.3.63: before the fix only the sync error was printed.
        let f = unfinished_clone(fail(4, "the server is busy"), Path::new("shared"));
        assert_eq!(f.exit, 4);
        assert_eq!(
            f.message,
            "the server is busy\nthe vault is set up; run `allmend sync` in shared to finish"
        );
    }

    proptest::proptest! {
        // R-3.3.62: a server URL and a vault id joined by `/` split back into both.
        #[test]
        fn split_remote_round_trips(
            https in proptest::bool::ANY,
            host in "[a-z0-9.-]{1,20}(:[0-9]{1,5})?(/[a-z0-9]{1,8}){0,2}",
            id in "[A-Za-z0-9_-]{1,64}",
            slash in proptest::bool::ANY,
        ) {
            let server = format!("{}://{host}", if https { "https" } else { "http" });
            let spec = format!("{server}/{id}{}", if slash { "/" } else { "" });
            let r = split_remote(&spec).unwrap();
            proptest::prop_assert_eq!(r.server, server);
            proptest::prop_assert_eq!(r.vault_id, id);
        }
    }

    #[test]
    fn transport_failures_map_to_exit_codes() {
        // R-3.3.53: unreachable or failing is 6; a refusal is 1.
        use vault_core::sync::TransportError as T;
        let exit = |e: T| transport_failure(&e).exit;
        assert_eq!(exit(T::Offline("x".into())), EXIT_SERVER);
        assert_eq!(exit(T::Protocol("x".into())), EXIT_SERVER);
        assert_eq!(
            exit(T::Server {
                status: 503,
                code: "store_unavailable".into()
            }),
            EXIT_SERVER
        );
        assert_eq!(exit(T::Unauthorized), 1);
        assert_eq!(exit(T::Forbidden), 1);
        assert_eq!(
            exit(T::Server {
                status: 422,
                code: "invalid_path".into()
            }),
            1
        );
        assert!(
            transport_failure(&T::Unauthorized)
                .message
                .contains("allmend login")
        );
    }
}
