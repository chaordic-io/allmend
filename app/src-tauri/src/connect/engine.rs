// SPDX-License-Identifier: AGPL-3.0-or-later
//! Connect's engine (R-3.6.75 to R-3.6.77): detection, plans, connecting, Undo, Disconnect and
//! the record of what Connect changed, over an [`Env`] (the home folder, the OS, the variables)
//! so tests run it in a temporary home with real files and real CLIs.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};
use vault_core::history::Actor;
use vault_core::session::{ApiError, Refusal};

use super::format::{self, Entry, Format};
use super::targets::{
    Arg, Base, CommandWay, EXTRA_DIRS, Field, FileWay, Os, Place, SandboxWay, TARGETS, Target, Way,
};

/// The longest a row's own command may run (R-3.6.76).
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

/// The most of a failed command's output shown.
const OUTPUT_LIMIT: usize = 4000;

/// The sandbox's vault folder (R-3.6.80).
pub const SANDBOX_VAULT: &str = "/vault";

/// The static CLIs each release carries for sandboxes (R-3.6.74, R-3.6.80).
pub const STATIC_BUILDS: &[&str] = &[
    "allmend-x86_64-unknown-linux-musl",
    "allmend-aarch64-unknown-linux-musl",
];

/// Where Connect looks and what it runs commands with.
#[derive(Debug, Clone)]
pub struct Env {
    /// This computer's OS.
    pub os: Os,
    /// The home folder.
    pub home: PathBuf,
    vars: BTreeMap<OsString, OsString>,
    /// Commands get only `vars` (a test's temporary home), not the app's environment.
    isolated: bool,
    /// Programs are also looked up in [`EXTRA_DIRS`].
    extra_dirs: bool,
}

/// The variable an end-to-end journey sets to give the app a home folder of its own. `HOME` does
/// that on Linux and macOS, but on Windows the home folder is the profile's known folder, which
/// no variable moves.
pub const TEST_HOME: &str = "ALLMEND_TEST_HOME";

/// The home folder: [`TEST_HOME`] when it is set to an absolute path, else the user's.
fn home_dir(test_home: Option<OsString>) -> Option<PathBuf> {
    test_home
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(dirs::home_dir)
}

impl Env {
    /// The app's own: this OS, the user's home, the process's variables.
    #[must_use]
    pub fn current() -> Option<Self> {
        Some(Self {
            os: Os::current(),
            home: home_dir(std::env::var_os(TEST_HOME))?,
            vars: std::env::vars_os().collect(),
            isolated: false,
            extra_dirs: true,
        })
    }

    /// An environment of only `vars`, for `os` and `home` (tests); programs are looked up on
    /// its `PATH` only, unless [`Env::with_extra_dirs`].
    #[must_use]
    pub fn isolated(os: Os, home: &Path, vars: &[(&str, &OsStr)]) -> Self {
        let mut map: BTreeMap<OsString, OsString> = vars
            .iter()
            .map(|(k, v)| (OsString::from(k), (*v).to_owned()))
            .collect();
        map.insert("HOME".into(), home.as_os_str().to_owned());
        Self {
            os,
            home: home.to_path_buf(),
            vars: map,
            isolated: true,
            extra_dirs: false,
        }
    }

    /// Also looks programs up in [`EXTRA_DIRS`].
    #[must_use]
    pub fn with_extra_dirs(mut self) -> Self {
        self.extra_dirs = true;
        self
    }

    /// Its `PATH`.
    #[must_use]
    pub fn path_var(&self) -> Option<OsString> {
        self.var("PATH").map(OsStr::to_os_string)
    }

    /// The variable `name`, when set and not empty.
    #[must_use]
    pub fn var(&self, name: &str) -> Option<&OsStr> {
        self.vars
            .get(OsStr::new(name))
            .map(OsString::as_os_str)
            .filter(|v| !v.is_empty())
    }

    fn base(&self, base: Base) -> Option<PathBuf> {
        let var_dir = |name: &str| {
            self.var(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        match (base, self.os) {
            (Base::Home, _) => Some(self.home.clone()),
            (Base::DotConfig, Os::Windows) | (Base::AppSupport, Os::Linux | Os::Windows) => None,
            (Base::DotConfig, _) => {
                Some(var_dir("XDG_CONFIG_HOME").unwrap_or_else(|| self.home.join(".config")))
            }
            (Base::AppSupport, Os::Macos) => {
                Some(self.home.join("Library").join("Application Support"))
            }
            (Base::AppData, Os::Windows) => Some(
                var_dir("APPDATA").unwrap_or_else(|| self.home.join("AppData").join("Roaming")),
            ),
            (Base::LocalAppData, Os::Windows) => Some(
                var_dir("LOCALAPPDATA").unwrap_or_else(|| self.home.join("AppData").join("Local")),
            ),
            (Base::AppData | Base::LocalAppData, _) | (Base::Root, Os::Windows) => None,
            (Base::Root, _) => Some(PathBuf::from("/")),
        }
    }

    /// The path `place` names on this OS, if it applies here.
    #[must_use]
    pub fn place(&self, place: &Place) -> Option<PathBuf> {
        if !place.os.contains(&self.os) {
            return None;
        }
        let mut path = self.base(place.base)?;
        for part in place.rel.split('/') {
            path.push(part);
        }
        Some(path)
    }

    /// The folders programs are looked up in: `PATH`, then [`EXTRA_DIRS`].
    fn program_dirs(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self
            .var("PATH")
            .map_or_else(Vec::new, |p| std::env::split_paths(p).collect());
        for (base, rel) in EXTRA_DIRS.iter().filter(|_| self.extra_dirs) {
            if let Some(mut dir) = self.base(*base) {
                for part in rel.split('/') {
                    dir.push(part);
                }
                dirs.push(dir);
            }
        }
        dirs
    }

    /// The program `name` on `PATH` (or in the usual folders), with Windows' extensions.
    #[must_use]
    pub fn find_program(&self, name: &str) -> Option<PathBuf> {
        let names: Vec<String> = if self.os == Os::Windows {
            ["exe", "cmd", "bat"]
                .iter()
                .map(|ext| format!("{name}.{ext}"))
                .collect()
        } else {
            vec![name.to_owned()]
        };
        self.program_dirs()
            .into_iter()
            .filter(|d| d.is_absolute())
            .flat_map(|d| names.iter().map(move |n| d.join(n)))
            .find(|p| is_program(p))
    }

    /// A command for `program`, with this environment and the program's folder first on `PATH`
    /// (an npm-installed CLI starts through `node` beside it, R-3.6.76).
    fn command(&self, program: &Path) -> Command {
        let mut c = windowless(program);
        if self.isolated {
            c.env_clear();
            c.envs(&self.vars);
        }
        let mut path: Vec<PathBuf> = program
            .parent()
            .map(Path::to_path_buf)
            .into_iter()
            .collect();
        path.extend(
            self.var("PATH")
                .map_or_else(Vec::new, |p| std::env::split_paths(p).collect::<Vec<_>>()),
        );
        if let Ok(joined) = std::env::join_paths(path) {
            c.env("PATH", joined);
        }
        c
    }
}

/// A command for `program` that, on Windows, opens no console window: the release app is a GUI
/// process (`windows_subsystem = "windows"`), and a console program it starts would otherwise
/// get a visible console of its own, flashing each time.
pub(super) fn windowless(program: &Path) -> Command {
    let c = Command::new(program);
    #[cfg(windows)]
    let c = {
        use std::os::windows::process::CommandExt as _;
        /// `CREATE_NO_WINDOW`, from the Win32 process creation flags.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = c;
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };
    c
}

fn is_program(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// `text` quoted for a POSIX shell (single quotes) or for Windows (double quotes), as needed.
#[must_use]
pub fn quote(os: Os, text: &str) -> String {
    let plain = !text.is_empty()
        && text.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || "_./:=@%+,-".contains(c)
                || (os == Os::Windows && c == '\\')
        });
    if plain {
        return text.to_owned();
    }
    if os == Os::Windows {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

fn quote_all(os: Os, parts: &[String]) -> String {
    parts
        .iter()
        .map(|p| quote(os, p))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A vault as Connect needs it.
#[derive(Debug, Clone)]
pub struct VaultRef {
    /// Its id in the app (the UI's).
    pub id: String,
    /// Its folder.
    pub root: PathBuf,
    /// Its name.
    pub name: String,
}

/// What the user asked to connect.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// The row's id, or `other`.
    pub target: String,
    /// The vault's id.
    pub vault: String,
    /// The agent's name, after `agent:`.
    pub agent: String,
    /// "Can only read".
    pub read_only: bool,
}

/// The MCP server a setup runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// Its name in the other app (`allmend-<vault>`).
    pub name: String,
    /// The program.
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
}

impl Server {
    /// The server for agent `agent` on the vault at `vault`, run by `cli`.
    #[must_use]
    pub fn new(name: String, cli: &str, vault: &str, agent: &str, read_only: bool) -> Self {
        let mut args = vec![
            "mcp".to_owned(),
            "--vault".to_owned(),
            vault.to_owned(),
            "--as".to_owned(),
            format!("agent:{agent}"),
        ];
        if read_only {
            args.push("--read-only".to_owned());
        }
        Self {
            name,
            command: cli.to_owned(),
            args,
        }
    }

    fn line(&self) -> Vec<String> {
        std::iter::once(self.command.clone())
            .chain(self.args.iter().cloned())
            .collect()
    }

    fn json(&self) -> Entry {
        Entry(vec![
            ("command".to_owned(), Value::String(self.command.clone())),
            ("args".to_owned(), json!(self.args)),
        ])
    }

    /// A row's arguments with this server in them.
    fn expand(&self, args: &[Arg]) -> Vec<String> {
        args.iter()
            .flat_map(|a| match a {
                Arg::Lit(s) => vec![(*s).to_owned()],
                Arg::Server => vec![self.name.clone()],
                Arg::Line => self.line(),
                Arg::LineJson => vec![serde_json::to_string(&self.json()).unwrap_or_default()],
            })
            .collect()
    }

    /// The entry a row's file holds for this server.
    fn entry(&self, fields: &[(&str, Field)]) -> Entry {
        let mut map = Vec::new();
        for (key, field) in fields {
            let value = match field {
                Field::Command => Value::String(self.command.clone()),
                Field::Args => json!(self.args),
                Field::Server => Value::String(self.name.clone()),
                Field::Str(s) => Value::String((*s).to_owned()),
                Field::Bool(b) => Value::Bool(*b),
                Field::Int(n) => json!(n),
                Field::StrList(items) => json!(items),
                Field::EmptyMap => Value::Object(Map::new()),
            };
            map.push(((*key).to_owned(), value));
        }
        Entry(map)
    }

    /// The generic Copy setup block: `{"mcpServers": {<name>: {command, args}}}`.
    fn generic_block(&self) -> String {
        format::block(Format::Json, "mcpServers", &self.name, &self.json())
    }
}

/// The agent's name checked as R-3.3.8 says (`agent:<name>`).
///
/// # Errors
/// `invalid` with `field: agent`.
pub fn check_agent(agent: &str) -> Result<String, ApiError> {
    let agent = agent.trim();
    match format!("agent:{agent}").parse::<Actor>() {
        Ok(Actor::Agent(name)) => Ok(name),
        Ok(_) | Err(_) => Err(
            ApiError::invalid(format!("`{agent}` can't be an agent's name")).with_field("agent"),
        ),
    }
}

/// The server name's base for a vault (R-3.6.75): `allmend-` and the name in lower case, every run
/// of other characters one `-`, at most 40 bytes; `allmend` when nothing is left.
#[must_use]
pub fn server_base(vault_name: &str) -> String {
    let mut slug = String::new();
    for c in vault_name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let mut slug = slug.trim_matches('-').to_owned();
    slug.truncate(40);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "allmend".to_owned()
    } else {
        format!("allmend-{slug}")
    }
}

/// One row as the UI lists it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetInfo {
    /// Its id.
    pub id: &'static str,
    /// Its product name.
    pub name: &'static str,
    /// The default agent name.
    pub default_agent: &'static str,
    /// Found on this computer.
    pub detected: bool,
    /// `command`, `file` or `copy` on this OS.
    pub connect: &'static str,
    /// The file a `file` row edits here.
    pub config_path: Option<String>,
    /// It runs in the user's own sandbox.
    pub sandbox: bool,
    /// The live check's hint.
    pub hint: super::targets::Hint,
}

/// Whether `target` is on this computer (R-3.6.75): a program on `PATH` or a place that exists.
#[must_use]
pub fn detected(env: &Env, target: &Target) -> bool {
    target
        .programs
        .iter()
        .any(|p| env.find_program(p).is_some())
        || target
            .found_at
            .iter()
            .filter_map(|p| env.place(p))
            .any(|p| p.exists())
}

/// The file a file row edits here: the app's variable when set, else the row's place for this OS.
#[must_use]
pub fn file_path(env: &Env, way: &FileWay) -> Option<PathBuf> {
    if let Some((var, name)) = way.moved_by
        && let Some(dir) = env.var(var).map(PathBuf::from).filter(|p| p.is_absolute())
    {
        return Some(dir.join(name));
    }
    way.places.iter().find_map(|p| env.place(p))
}

/// Every row, detected first, each group in the table's order.
#[must_use]
pub fn overview(env: &Env) -> Vec<TargetInfo> {
    let mut rows: Vec<TargetInfo> = TARGETS
        .iter()
        .map(|t| {
            let (connect, config_path) = match &t.way {
                Way::Command(_) => ("command", None),
                Way::File(f) => match file_path(env, f) {
                    Some(p) => ("file", Some(p.display().to_string())),
                    None => ("copy", None),
                },
            };
            TargetInfo {
                id: t.id,
                name: t.name,
                default_agent: t.default_agent,
                detected: detected(env, t),
                connect,
                config_path,
                sandbox: t.sandbox.is_some(),
                hint: t.hint,
            }
        })
        .collect();
    rows.sort_by_key(|r| !r.detected);
    rows
}

/// What a connection changes, as the UI shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    /// A config file edit.
    File {
        /// The file.
        path: String,
        /// It doesn't exist yet.
        created: bool,
        /// A unified line diff.
        diff: String,
    },
    /// The row's own command.
    Command {
        /// The command, quoted.
        command: String,
        /// The folder it runs in.
        folder: Option<String>,
    },
}

/// Why a plan offers Copy setup only (R-3.6.76), as [`Plan::copy_reason`] says it. The UI
/// decodes exactly these (`COPY_REASONS` in `app/src/platform/agents.ts`, pinned by
/// `tests/core_bridge.rs`).
pub mod copy_reason {
    /// The app isn't found here, or its config file isn't known.
    pub const UNCONFIRMED: &str = "unconfirmed";
    /// No `allmend` for the setup to run.
    pub const NO_CLI: &str = "noCli";
    /// The config file can't be read or edited safely.
    pub const UNREADABLE: &str = "unreadable";
    /// The config file, or its folder, can't be written.
    pub const READ_ONLY: &str = "readOnly";
    /// Every reason.
    pub const ALL: &[&str] = &[UNCONFIRMED, NO_CLI, UNREADABLE, READ_ONLY];
}

/// A plan (R-3.6.76).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// The row, or `other`.
    pub target: String,
    /// The vault's id.
    pub vault: String,
    /// The agent's name.
    pub agent: String,
    /// "Can only read".
    pub read_only: bool,
    /// The server's name.
    pub server_name: String,
    /// The server's command line, quoted.
    pub line: String,
    /// Copy setup's block.
    pub setup: String,
    /// What Connect would change; `None`: Copy setup only.
    pub change: Option<Change>,
    /// Why there is no change: one of [`copy_reason::ALL`].
    pub copy_reason: Option<&'static str>,
    /// What the plan was made from, checked again on connect.
    pub token: String,
}

/// What connecting does, besides what the plan shows.
#[derive(Debug, Clone)]
enum Action {
    File {
        path: PathBuf,
        /// The file written: `path`, or the end of its symbolic links (R-3.6.76).
        written: PathBuf,
        before: Option<String>,
        after: String,
        entry: Value,
    },
    Command {
        program: PathBuf,
        args: Vec<String>,
        remove: Vec<String>,
        cwd: Option<PathBuf>,
    },
    Copy,
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The record of one connection, in `connections.json` (R-3.6.77).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Record {
    /// Its id.
    pub id: String,
    /// The row.
    pub target: String,
    /// The vault's folder.
    pub vault: String,
    /// The vault's name.
    pub vault_name: String,
    /// The agent's name.
    pub agent: String,
    /// "Can only read".
    pub read_only: bool,
    /// The server's name.
    pub server: String,
    /// `command` or `file`.
    pub how: String,
    /// The file, for `file`.
    pub file: Option<String>,
    /// The entry written, for `file`.
    pub entry: Option<Value>,
    /// The file written, when `file` is a symbolic link to it (R-3.6.76): Undo restores it only
    /// while `file` still leads there.
    #[serde(default)]
    pub link_target: Option<String>,
    /// The backup, when the file existed (beside the file written).
    pub backup: Option<String>,
    /// The backup's SHA-256 when it was written: the backup file is shared by every Connect and
    /// Disconnect of that file, so Undo restores it only while it still holds this one's.
    #[serde(default)]
    pub backup_hash: Option<String>,
    /// The record this connection replaced (the same vault connected again on the row): Undo
    /// brings the entry back, so it brings this record back too.
    #[serde(default)]
    pub previous: Option<Box<Record>>,
    /// The file didn't exist before.
    pub created: bool,
    /// The folders Connect made for the file it created, innermost first: Undo removes them
    /// again while they are empty, so an app Connect made a folder for isn't detected after it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub created_dirs: Vec<String>,
    /// The file's SHA-256 after the write.
    pub hash_after: Option<String>,
    /// When.
    pub connected_at: Timestamp,
    /// Fields this build doesn't know (written by another version of the app, or by hand): kept
    /// as they are when the records are saved again (R-3.6.77).
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// The version of `connections.json` this build writes, and the newest it reads (R-3.6.77).
pub const RECORDS_VERSION: u32 = 1;

/// `connections.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Records {
    /// The file's version.
    #[serde(default)]
    pub version: u32,
    /// The connections, oldest first.
    #[serde(default)]
    pub connections: Vec<Record>,
    /// Fields this build doesn't know, kept as they are (R-3.6.77).
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Why `connections.json` can't be changed now (R-3.6.77): Connect, Disconnect, Undo and Forget
/// refuse, and nothing is written, since saving would drop what the file holds.
pub use vault_core::session::Locked;

/// What reading `connections.json` found.
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded {
    /// The records (none when the file doesn't exist yet).
    Ready(Records),
    /// The file is there but isn't JSON this build reads: it is moved aside before anything is
    /// saved ([`move_aside`]), never overwritten.
    Damaged,
    /// The file can't be changed now; `records` is what could be read of it, for the list.
    Locked {
        /// Why.
        why: Locked,
        /// What could be read.
        records: Records,
        /// What went wrong, in English, for logs.
        message: String,
    },
}

impl Records {
    /// Reads `file` (R-3.6.77). A missing file is no records; one that can't be read, or that a
    /// newer version wrote, is [`Loaded::Locked`]; one that isn't JSON (or isn't this shape) is
    /// [`Loaded::Damaged`]. None of these is ever overwritten by the next save: the file is the
    /// only way back for what Connect changed in other apps' files.
    #[must_use]
    pub fn load(file: &Path) -> Loaded {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Loaded::Ready(Self::default());
            }
            Err(e) => {
                return Loaded::Locked {
                    why: Locked::Unreadable,
                    records: Self::default(),
                    message: e.to_string(),
                };
            }
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return Loaded::Damaged;
        };
        let version = value.get("version").and_then(Value::as_u64);
        let parsed = serde_json::from_value::<Self>(value);
        if version.is_some_and(|v| v > u64::from(RECORDS_VERSION)) {
            return Loaded::Locked {
                why: Locked::NewerVersion,
                records: parsed.unwrap_or_default(),
                message: format!(
                    "version {} is newer than {RECORDS_VERSION}",
                    version.unwrap_or_default()
                ),
            };
        }
        parsed.map_or(Loaded::Damaged, Loaded::Ready)
    }

    /// Writes them to `file`, atomically, as [`RECORDS_VERSION`], with the fields this build
    /// doesn't know kept.
    ///
    /// # Errors
    /// IO errors.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let mut out = self.clone();
        out.version = RECORDS_VERSION;
        let text = serde_json::to_string_pretty(&out).map_err(std::io::Error::other)?;
        write_atomic(file, text.as_bytes())
    }

    fn of(&self, target: &str, vault: &Path) -> Option<&Record> {
        self.connections
            .iter()
            .find(|r| r.target == target && Path::new(&r.vault) == vault)
    }
}

/// Moves a damaged `connections.json` aside, to `connections.json.damaged-<UTC time>` in the same
/// folder (R-3.6.77), never over a file already there; returns where it went.
///
/// # Errors
/// IO errors: the file then stays where it is, and nothing is saved over it.
pub fn move_aside(file: &Path, now: Timestamp) -> std::io::Result<PathBuf> {
    let name = file
        .file_name()
        .map_or_else(|| "connections.json".into(), |n| n.to_string_lossy());
    let stamp = now.strftime("%Y%m%dT%H%M%SZ");
    // Bounded: a thousand in one second means something else is wrong; nothing is moved then.
    let kept = (1..=1000)
        .map(|n| {
            let suffix = if n == 1 {
                String::new()
            } else {
                format!("-{n}")
            };
            file.with_file_name(format!("{name}.damaged-{stamp}{suffix}"))
        })
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::AlreadyExists))?;
    std::fs::rename(file, &kept)?;
    Ok(kept)
}

/// The most symbolic links followed from one path, as Linux counts them (`ELOOP`).
const MAX_LINKS: usize = 40;

/// The file a write to `path` changes (R-3.6.76): `path` itself, or, when it is a symbolic link
/// (a dotfiles repository, GNU stow, yadm, home-manager), the file at the end of its chain, so
/// the link stays a link. The end may not exist yet (a link to a file still to be made).
///
/// # Errors
/// A chain that loops or is longer than [`MAX_LINKS`]; IO errors reading a link.
pub fn resolve_link(path: &Path) -> std::io::Result<PathBuf> {
    let mut at = path.to_path_buf();
    let mut seen = std::collections::HashSet::new();
    loop {
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => {
                if !seen.insert(at.clone()) || seen.len() > MAX_LINKS {
                    return Err(std::io::Error::other("a symbolic link that loops"));
                }
                let to = std::fs::read_link(&at)?;
                // A relative link is relative to its own folder; an absolute one replaces it.
                at = at.parent().map_or_else(|| to.clone(), |dir| dir.join(&to));
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            Ok(_) | Err(_) if seen.is_empty() => return Ok(at),
            // The end of a chain, named without `..` (only the OS may resolve those, since a
            // folder can be a link too), so the record and the backup name the real place.
            Ok(_) | Err(_) => return Ok(real_place(&at)),
        }
    }
}

/// `at` with its deepest folder that exists resolved by the OS and the rest, still to be made,
/// joined on as named. So the end of a link to a file in folders not made yet is named the same
/// before and after Connect makes them: resolving only an existing parent named it one way at
/// Connect and another at Undo when a folder above was a link (macOS's `/var` →
/// `/private/var`, a linked dotfiles folder), and Undo took its own file for a change
/// (found on the first macOS gate run, 2026-12-11).
fn real_place(at: &Path) -> PathBuf {
    let Some(name) = at.file_name() else {
        return at.to_path_buf();
    };
    let mut missing = vec![name.to_os_string()];
    let mut dir = at.parent();
    while let Some(d) = dir {
        if let Ok(real) = std::fs::canonicalize(d) {
            return missing.iter().rev().fold(real, |p, n| p.join(n));
        }
        match d.file_name() {
            Some(n) => missing.push(n.to_os_string()),
            None => break,
        }
        dir = d.parent();
    }
    at.to_path_buf()
}

/// Whether the file `resolved` (from [`resolve_link`]) may be replaced: it isn't read-only and,
/// on Unix, neither is its folder (a home-manager link into the read-only Nix store), and this
/// user may write both (R-3.6.76).
pub(super) fn writable(resolved: &Path) -> bool {
    let read_only = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.permissions().readonly());
    // A Windows folder's read-only attribute doesn't stop files being made in it.
    let dir_read_only = cfg!(unix) && resolved.parent().is_some_and(read_only);
    !read_only(resolved) && !dir_read_only && may_write(resolved)
}

/// Whether this user may replace `file` through a copy beside it and a rename: write access to
/// the file when it exists, and to its folder (or, when that is still to be made, the nearest
/// folder that exists). The permission bits alone don't say it: a `~/.codex` that `sudo codex`
/// made is root's, mode 0755, and has write bits set (R-3.6.76).
#[cfg(unix)]
fn may_write(file: &Path) -> bool {
    use rustix::fs::{Access, access};
    use rustix::io::Errno;
    match access(file, Access::WRITE_OK) {
        Ok(()) | Err(Errno::NOENT) => {}
        Err(_) => return false,
    }
    let mut dir = file.parent();
    while let Some(d) = dir {
        match access(d, Access::WRITE_OK) {
            Ok(()) => return true,
            Err(Errno::NOENT) => dir = d.parent(),
            Err(_) => return false,
        }
    }
    true
}

/// On Windows the read-only attribute is what stops a write (an ACL that denies it is told
/// when the write fails).
#[cfg(not(unix))]
fn may_write(_file: &Path) -> bool {
    true
}

/// Writes `bytes` to `file` through a copy beside it and a rename, keeping the file's
/// permissions when it exists; creates its folder. A symbolic link is written through: its
/// target is replaced, in the target's own folder, and the link stays (R-3.6.76).
///
/// # Errors
/// IO errors; a symbolic link that loops.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let file = &resolve_link(file)?;
    let like = std::fs::metadata(file).ok();
    replace(file, bytes, like.as_ref())
}

/// Replaces `file` (no link: [`resolve_link`]'s result) with `bytes` through a copy beside it
/// and a rename, the copy given `like`'s permissions (else readable only by its owner) before
/// anything is written to it; creates its folder. A failure leaves `file` as it was.
fn replace(file: &Path, bytes: &[u8], like: Option<&std::fs::Metadata>) -> std::io::Result<()> {
    let dir = file
        .parent()
        .ok_or_else(|| std::io::Error::other("a file without a folder"))?;
    std::fs::create_dir_all(dir)?;
    let name = file
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let temp = dir.join(format!(".{name}.allmend-{}.tmp", std::process::id()));
    // A stale copy from a crashed run is replaced; the new one is created with the file's
    // permissions before anything is written to it, since another app's config may hold its own
    // secrets.
    let _ = std::fs::remove_file(&temp);
    let mut out = create_private(&temp, like)?;
    let written = (|| {
        if let Some(meta) = like {
            std::fs::set_permissions(&temp, meta.permissions())?;
        }
        std::io::Write::write_all(&mut out, bytes)?;
        out.sync_all()?;
        drop(out);
        std::fs::rename(&temp, file)
    })();
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

/// The folders a write to `file` would create: the missing ones above it, innermost first.
pub(super) fn missing_dirs(file: &Path) -> Vec<PathBuf> {
    file.ancestors()
        .skip(1)
        .take_while(|d| !d.as_os_str().is_empty() && std::fs::symlink_metadata(d).is_err())
        .map(Path::to_path_buf)
        .collect()
}

/// Removes `dirs` (from [`missing_dirs`], innermost first) while they are empty: what a write
/// created goes again, and a folder something else was put in since stays, with those above it.
pub(super) fn remove_empty_dirs(dirs: &[PathBuf]) {
    for dir in dirs {
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
    }
}

/// Creates `file`, which must not exist, readable only by its owner (on Unix, the mode of
/// `like` when given) before anything is written to it.
fn create_private(file: &Path, like: Option<&std::fs::Metadata>) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        options.mode(like.map_or(0o600, |m| m.permissions().mode() & 0o7777));
    }
    #[cfg(not(unix))]
    let _ = like;
    options.open(file)
}

/// The server name for `target` on `vault`: the one already recorded, else the base with
/// `-2`, `-3` … when another vault took it on this row (R-3.6.75; the decision's conventions).
fn server_name(records: &Records, target: &str, vault: &VaultRef) -> String {
    if let Some(r) = records.of(target, &vault.root) {
        return r.server.clone();
    }
    let base = server_base(&vault.name);
    let taken = |name: &str| {
        records
            .connections
            .iter()
            .any(|r| r.target == target && r.server == name)
    };
    if !taken(&base) {
        return base;
    }
    // At most as many names as records are taken, so one of these is free.
    (2..=records.connections.len() + 2)
        .map(|n| format!("{base}-{n}"))
        .find(|n| !taken(n))
        .unwrap_or(base)
}

/// Everything a plan needs besides the request.
pub struct Context<'a> {
    /// Where.
    pub env: &'a Env,
    /// The CLI the setups run; `None`: Copy setup only.
    pub cli: Option<&'a Path>,
    /// What Connect changed before.
    pub records: &'a Records,
}

/// The request's agent name, checked, and its row (`None` for `other`).
fn resolve(request: &Request) -> Result<(String, Option<&'static Target>), ApiError> {
    let agent = check_agent(&request.agent)?;
    let target = super::targets::target(&request.target);
    if target.is_none() && request.target != "other" {
        return Err(ApiError::not_found(format!(
            "no agent app `{}`",
            request.target
        )));
    }
    Ok((agent, target))
}

fn plan_inner(
    cx: &Context<'_>,
    request: &Request,
    vault: &VaultRef,
) -> Result<(Plan, Action), ApiError> {
    let (agent, target) = resolve(request)?;
    let server = server_name(cx.records, &request.target, vault);
    let vault_dir = vault.root.display().to_string();
    let cli = cx.cli.map(|p| p.display().to_string());
    let shown_cli = cli.clone().unwrap_or_else(|| "allmend".to_owned());
    let server = Server::new(server, &shown_cli, &vault_dir, &agent, request.read_only);
    let line = quote_all(cx.env.os, &server.line());
    let mut plan = Plan {
        target: request.target.clone(),
        vault: vault.id.clone(),
        agent,
        read_only: request.read_only,
        server_name: server.name.clone(),
        line,
        setup: server.generic_block(),
        change: None,
        copy_reason: None,
        token: String::new(),
    };
    let mut action = Action::Copy;
    match target.map(|t| &t.way) {
        None => {}
        Some(Way::File(way)) => {
            let entry = server.entry(way.entry);
            plan.setup = format::block(way.format, way.table, &server.name, &entry);
            match (file_path(cx.env, way), cli.is_some()) {
                (None, _) => plan.copy_reason = Some(copy_reason::UNCONFIRMED),
                (Some(_), false) => plan.copy_reason = Some(copy_reason::NO_CLI),
                (Some(path), true) => match file_change(&path, way, &server.name, &entry) {
                    Ok((change, a)) => {
                        plan.change = Some(change);
                        action = a;
                    }
                    Err((why, reason)) => {
                        // Expected (a file with comments, say): Copy setup instead. The path
                        // names the user and a parser's message quotes the file, which may hold
                        // the app's own secrets, so only the fixed reason is logged (E9).
                        tracing::warn!(app = %request.target, "Connect can't edit the app's config file: {reason}");
                        plan.copy_reason = Some(why);
                    }
                },
            }
        }
        Some(Way::Command(way)) => match (cx.env.find_program(way.program), cli.is_some()) {
            (_, false) => plan.copy_reason = Some(copy_reason::NO_CLI),
            // The row's program isn't here: the command to run once it is, as Copy setup.
            (None, true) => plan.copy_reason = Some(copy_reason::UNCONFIRMED),
            (Some(program), true) => {
                let (change, a) = command_change(cx.env, way, &program, &server, vault);
                plan.change = Some(change);
                action = a;
            }
        },
    }
    plan.token = token(&plan, &action);
    Ok((plan, action))
}

/// The planned edit of `path`, or why it can't be made: the plan's copy reason and a fixed
/// reason for the log, never the file's own text (see [`plan_inner`]). A symbolic link is
/// edited through: the file at its end is the one written (R-3.6.76).
fn file_change(
    path: &Path,
    way: &FileWay,
    server: &str,
    entry: &Entry,
) -> Result<(Change, Action), (&'static str, &'static str)> {
    use copy_reason::{READ_ONLY, UNREADABLE};
    let written = resolve_link(path)
        .map_err(|_| (UNREADABLE, "a symbolic link that loops or can't be read"))?;
    let before = match std::fs::read(&written) {
        Ok(bytes) => Some(String::from_utf8(bytes).map_err(|_| (UNREADABLE, "not UTF-8 text"))?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err((UNREADABLE, "the file can't be read")),
    };
    if !writable(&written) {
        return Err((READ_ONLY, "the file is read-only"));
    }
    let after = format::set(way.format, before.as_deref(), way.table, server, entry)
        .map_err(|_| (UNREADABLE, "the file can't be edited safely"))?;
    let shown = path.display().to_string();
    let lines = diffy::create_patch(before.as_deref().unwrap_or(""), &after);
    let diff = diffy::PatchFormatter::new()
        .fmt_patch(&lines)
        .to_string()
        .replacen("--- original", &format!("--- {shown}"), 1)
        .replacen("+++ modified", &format!("+++ {shown}"), 1);
    Ok((
        Change::File {
            path: shown,
            created: before.is_none(),
            diff,
        },
        Action::File {
            path: path.to_path_buf(),
            written,
            before,
            after,
            entry: entry.value(),
        },
    ))
}

fn command_change(
    env: &Env,
    way: &CommandWay,
    program: &Path,
    server: &Server,
    vault: &VaultRef,
) -> (Change, Action) {
    let args = server.expand(way.add);
    let remove = server.expand(way.remove);
    let cwd = way.in_vault.then(|| vault.root.clone());
    let shown: Vec<String> = std::iter::once(way.program.to_owned())
        .chain(args.iter().cloned())
        .collect();
    (
        Change::Command {
            command: quote_all(env.os, &shown),
            folder: cwd.as_ref().map(|p| p.display().to_string()),
        },
        Action::Command {
            program: program.to_path_buf(),
            args,
            remove,
            cwd,
        },
    )
}

fn token(plan: &Plan, action: &Action) -> String {
    let mut h = Sha256::new();
    for part in [
        &plan.target,
        &plan.vault,
        &plan.agent,
        &plan.server_name,
        &plan.line,
    ] {
        h.update(part.as_bytes());
        h.update([0]);
    }
    h.update([u8::from(plan.read_only)]);
    match action {
        Action::File {
            before,
            after,
            path,
            written,
            ..
        } => {
            h.update(path.display().to_string().as_bytes());
            h.update([0]);
            h.update(written.display().to_string().as_bytes());
            h.update(
                before
                    .as_deref()
                    .map_or_else(|| "\u{0}absent".to_owned(), |b| sha256(b.as_bytes()))
                    .as_bytes(),
            );
            h.update(after.as_bytes());
        }
        Action::Command { args, .. } => {
            for a in args {
                h.update(a.as_bytes());
                h.update([0]);
            }
        }
        Action::Copy => h.update(b"copy"),
    }
    hex::encode(&h.finalize()[..16])
}

/// The plan for `request` on `vault` (R-3.6.76). A file Connect can't edit, or a row without a
/// way here, is Copy setup with its reason; nothing is changed.
///
/// # Errors
/// `invalid` for an agent name R-3.3.8 refuses; `notFound` for an unknown row.
pub fn plan(cx: &Context<'_>, request: &Request, vault: &VaultRef) -> Result<Plan, ApiError> {
    plan_inner(cx, request, vault).map(|(p, _)| p)
}

/// How a connect ended.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Outcome {
    /// Connected; the record written.
    Connected {
        /// The new connection.
        record: Box<Record>,
    },
    /// The file changed since the plan was shown (or the plan changed): review again.
    ChangedSincePlan,
    /// The row's command failed or timed out; its output.
    Failed {
        /// What it printed.
        output: String,
    },
}

/// Runs `program` with `args` in `cwd`, at most [`COMMAND_TIMEOUT`]; its output, or why it failed.
fn run(
    env: &Env,
    program: &Path,
    args: &[String],
    cwd: Option<&Path>,
    timeout: Duration,
) -> Result<String, String> {
    let mut c = env.command(program);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        c.current_dir(dir);
    }
    let mut child = c
        .spawn()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    // Each pipe is read on a thread of its own; a program that left a child holding a pipe
    // open is waited for only briefly once it ended.
    let take = |r: Option<Box<dyn std::io::Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut buf);
            }
            let _ = tx.send(buf);
        });
        rx
    };
    let out = take(
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
    );
    let err = take(
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
    );
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let grace = Duration::from_secs(2);
    let mut text =
        String::from_utf8_lossy(&out.recv_timeout(grace).unwrap_or_default()).into_owned();
    text.push_str(&String::from_utf8_lossy(
        &err.recv_timeout(grace).unwrap_or_default(),
    ));
    if text.len() > OUTPUT_LIMIT {
        let mut cut = OUTPUT_LIMIT;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
    }
    match status {
        Some(s) if s.success() => Ok(text),
        Some(s) => Err(format!("{text}\n({s})").trim().to_owned()),
        None => Err(format!("{text}\n(stopped after {} s)", timeout.as_secs())
            .trim()
            .to_owned()),
    }
}

fn new_id(seed: &str, now: Timestamp) -> String {
    let h = sha256(
        format!(
            "{seed}\u{0}{}\u{0}{}",
            now.as_nanosecond(),
            std::process::id()
        )
        .as_bytes(),
    );
    format!("c-{}", &h[..16])
}

/// The backup beside a file Connect changes: `<file>.allmend-backup` (R-3.6.76).
#[must_use]
pub fn backup_of(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map_or_else(OsString::new, OsStr::to_os_string);
    name.push(".allmend-backup");
    path.with_file_name(name)
}

/// Writes `bytes` as the backup of `file`, with the file's own permissions: another app's config
/// may hold its own secrets (another server's token), which the backup must not expose. The
/// backup of a symbolic link goes beside its target (R-3.6.76).
///
/// # Errors
/// IO errors; a symbolic link that loops.
pub fn write_backup(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let file = &resolve_link(file)?;
    let meta = std::fs::metadata(file)?;
    // Through a copy and a rename: a write that fails leaves the backup there was.
    replace(&backup_of(file), bytes, Some(&meta))
}

/// Connects as `request` says, when the plan made now has `token` (R-3.6.76), and records it
/// in `records` (R-3.6.77). The caller saves the records.
///
/// # Errors
/// As [`plan`]; `invalid` for a Copy setup plan; `io` when the file can't be written.
pub fn connect(
    cx: &Context<'_>,
    records: &mut Records,
    request: &Request,
    vault: &VaultRef,
    token: &str,
    now: Timestamp,
) -> Result<Outcome, ApiError> {
    let (plan, action) = plan_inner(cx, request, vault)?;
    if plan.token != token {
        return Ok(Outcome::ChangedSincePlan);
    }
    let io = |e: std::io::Error| ApiError::io(e.to_string());
    let mut record = Record {
        id: new_id(
            &format!(
                "{}\u{0}{}\u{0}{}",
                plan.target,
                vault.root.display(),
                plan.server_name
            ),
            now,
        ),
        target: plan.target.clone(),
        vault: vault.root.display().to_string(),
        vault_name: vault.name.clone(),
        agent: plan.agent.clone(),
        read_only: plan.read_only,
        server: plan.server_name.clone(),
        how: String::new(),
        file: None,
        entry: None,
        link_target: None,
        backup: None,
        backup_hash: None,
        previous: None,
        created: false,
        created_dirs: Vec::new(),
        hash_after: None,
        connected_at: now,
        other: Map::new(),
    };
    match action {
        Action::Copy => {
            return Err(ApiError::invalid(
                "this agent app is set up with Copy setup",
            ));
        }
        Action::File {
            path,
            written,
            before,
            after,
            entry,
        } => {
            // The plan resolved the link just now (the token covers it): the target is written,
            // its backup beside it, and the link stays.
            let backup = backup_of(&written);
            if let Some(before) = &before {
                write_backup(&written, before.as_bytes()).map_err(io)?;
            }
            let made = missing_dirs(&written);
            write_atomic(&written, after.as_bytes()).map_err(io)?;
            record.created_dirs = made.iter().map(|d| d.display().to_string()).collect();
            record.how = "file".into();
            record.file = Some(path.display().to_string());
            record.link_target = (written != path).then(|| written.display().to_string());
            record.entry = Some(entry);
            record.backup = before.is_some().then(|| backup.display().to_string());
            record.backup_hash = before.as_deref().map(|b| sha256(b.as_bytes()));
            // Only one step back: that record's own Undo can't apply any more (the backup
            // now holds this Connect's copy), so what it replaced is never needed.
            record.previous = records.of(&plan.target, &vault.root).map(|r| {
                Box::new(Record {
                    previous: None,
                    ..r.clone()
                })
            });
            record.created = before.is_none();
            record.hash_after = Some(sha256(after.as_bytes()));
        }
        Action::Command {
            program,
            args,
            remove,
            cwd,
        } => {
            // Connecting again replaces our own server: its command refuses a name it has.
            let removed = records.of(&plan.target, &vault.root).is_some()
                && run(cx.env, &program, &remove, cwd.as_deref(), COMMAND_TIMEOUT).is_ok();
            if let Err(output) = run(cx.env, &program, &args, cwd.as_deref(), COMMAND_TIMEOUT) {
                tracing::warn!(app = %plan.target, "the agent app's command failed");
                // Our earlier server is gone from the other app now: its record goes too, so
                // the list doesn't show a connection that no longer exists.
                if removed {
                    records.connections.retain(|r| {
                        !(r.target == plan.target && Path::new(&r.vault) == vault.root)
                    });
                }
                return Ok(Outcome::Failed { output });
            }
            record.how = "command".into();
        }
    }
    records
        .connections
        .retain(|r| !(r.target == record.target && r.vault == record.vault));
    records.connections.push(record.clone());
    Ok(Outcome::Connected {
        record: Box::new(record),
    })
}

/// A connection's state now (R-3.6.77).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Our entry is there as we wrote it (a command connection: as far as Connect knows).
    Connected,
    /// Our key holds something else: changed by hand.
    Changed,
    /// Our key is gone.
    Gone,
    /// The row isn't one this build has (written by a newer version or by hand) and the other
    /// app may still hold the connection: this build can't disconnect it, so it must be removed
    /// in that app or with a newer version; Forget drops the record (review questions
    /// app-shell#4 and Q21, decision 2026-12-21-the-owner-answers-the-21-open-review-questions).
    Unknown,
}

/// Whether the other app plainly no longer holds the connection of `record`, a record of a row
/// this build doesn't have (R-3.6.77; Q21 of docs/proposals/review-answers-2026-12-21.md, "check,
/// keep if unsure"). Without the row this build knows neither the file's format nor where the
/// entry sits, so it only looks: the recorded file (not a link) is gone, or it no longer
/// mentions the server's name anywhere. Anything else (a command connection, a file that can't
/// be read, a dangling link, a name that could be written escaped) is unsure: `false`.
fn unknown_row_gone(record: &Record) -> bool {
    let plain_name = !record.server.is_empty()
        && record
            .server
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let (true, Some(file)) = (record.how == "file" && plain_name, record.file.as_deref()) else {
        return false;
    };
    let path = Path::new(file);
    match std::fs::read(path) {
        Ok(bytes) => !bytes
            .windows(record.server.len())
            .any(|w| w == record.server.as_bytes()),
        // A link whose end is missing may be a dotfiles folder not there just now.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::symlink_metadata(path).is_err()
        }
        Err(_) => false,
    }
}

fn file_target(record: &Record) -> Option<(&'static FileWay, PathBuf)> {
    let Some(Target {
        way: Way::File(way),
        ..
    }) = super::targets::target(&record.target)
    else {
        return None;
    };
    Some((way, PathBuf::from(record.file.as_deref()?)))
}

/// The state of `record`, and whether Undo applies (the file is as Connect left it).
#[must_use]
pub fn state(record: &Record) -> (State, bool) {
    if super::targets::target(&record.target).is_none() {
        let now = if unknown_row_gone(record) {
            State::Gone
        } else {
            State::Unknown
        };
        return (now, false);
    }
    let Some((way, path)) = file_target(record) else {
        return (State::Connected, false);
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return (State::Gone, false);
    };
    let undo = written_now(record, &path).is_some_and(|w| writable(&w))
        && record.hash_after.as_deref() == Some(sha256(text.as_bytes()).as_str())
        && backup_holds(record);
    match format::get(way.format, &text, way.table, &record.server) {
        Ok(Some(v)) if Some(&v) == record.entry.as_ref() => (State::Connected, undo),
        Ok(None) => (State::Gone, undo),
        Ok(Some(_)) | Err(_) => (State::Changed, undo),
    }
}

/// The file Connect wrote for `record` (at `path`), while `path` still leads there: a link that
/// leads elsewhere now, or has become a link, is a change (R-3.6.77).
fn written_now(record: &Record, path: &Path) -> Option<PathBuf> {
    let written = record
        .link_target
        .as_deref()
        .map_or_else(|| path.to_path_buf(), PathBuf::from);
    (resolve_link(path).ok().as_ref() == Some(&written)).then_some(written)
}

/// Refuses to write `path` when the file at its link's end is read-only (or, on Unix, in a
/// read-only folder): it is never written, by Disconnect and Undo as by Connect (R-3.6.76).
/// The refusal names the file, so the app says which one is read-only.
pub(super) fn refuse_read_only(path: &Path) -> Result<(), ApiError> {
    let resolved = resolve_link(path).map_err(|e| ApiError::io(e.to_string()))?;
    if writable(&resolved) {
        Ok(())
    } else {
        let shown = resolved.display().to_string();
        Err(
            ApiError::conflict(format!("{shown} is read-only, so it was left as it is"))
                .with_refusal(Refusal::ReadOnly { path: shown }),
        )
    }
}

/// Whether what Undo would restore is the file as it was before this Connect: nothing to restore
/// for a file Connect created, else the shared backup still holding this Connect's copy.
fn backup_holds(record: &Record) -> bool {
    if record.created {
        return true;
    }
    let (Some(backup), Some(hash)) = (record.backup.as_deref(), record.backup_hash.as_deref())
    else {
        return false;
    };
    std::fs::read(backup).is_ok_and(|b| sha256(&b) == hash)
}

/// How Disconnect ended.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum Disconnected {
    /// Our entry was removed.
    Removed,
    /// Our key was changed by hand: left alone, the record kept.
    Changed,
    /// Our key was already gone: the record dropped.
    Gone,
    /// The row's command failed; its output.
    Failed {
        /// What it printed.
        output: String,
    },
    /// The row isn't one this build has and the other app may still hold the connection:
    /// nothing done, the record kept, Forget drops it (review questions app-shell#4 and Q21).
    Unknown,
}

fn find_record(records: &Records, id: &str) -> Result<Record, ApiError> {
    records
        .connections
        .iter()
        .find(|r| r.id == id)
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("no connection `{id}`")))
}

/// Disconnects the connection `id` (R-3.6.77).
///
/// # Errors
/// `notFound` for an unknown id; `conflict` when the file is read-only (nothing written); `io`
/// when the file can't be written. A row this build doesn't have is [`Disconnected::Unknown`],
/// or [`Disconnected::Gone`] when its other app plainly no longer has the connection.
pub fn disconnect(env: &Env, records: &mut Records, id: &str) -> Result<Disconnected, ApiError> {
    let record = find_record(records, id)?;
    let io = |e: std::io::Error| ApiError::io(e.to_string());
    let outcome = match super::targets::target(&record.target).map(|t| &t.way) {
        Some(Way::Command(way)) => {
            let program = env.find_program(way.program);
            let cwd = way.in_vault.then(|| PathBuf::from(&record.vault));
            let server = Server {
                name: record.server.clone(),
                command: String::new(),
                args: Vec::new(),
            };
            match program {
                None => Disconnected::Failed {
                    output: format!("`{}` isn't on this computer any more", way.program),
                },
                Some(program) => match run(
                    env,
                    &program,
                    &server.expand(way.remove),
                    cwd.as_deref(),
                    COMMAND_TIMEOUT,
                ) {
                    Ok(_) => Disconnected::Removed,
                    Err(output) => Disconnected::Failed { output },
                },
            }
        }
        Some(Way::File(way)) => {
            let path = PathBuf::from(record.file.as_deref().unwrap_or_default());
            match std::fs::read_to_string(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Disconnected::Gone,
                Err(e) => return Err(io(e)),
                Ok(text) => match format::get(way.format, &text, way.table, &record.server) {
                    Ok(None) => Disconnected::Gone,
                    Ok(Some(v)) if Some(&v) == record.entry.as_ref() => {
                        let after = format::remove(way.format, &text, way.table, &record.server)
                            .ok()
                            .flatten()
                            .ok_or_else(|| ApiError::invalid("the file can't be edited"))?;
                        refuse_read_only(&path)?;
                        write_backup(&path, text.as_bytes()).map_err(io)?;
                        write_atomic(&path, after.as_bytes()).map_err(io)?;
                        Disconnected::Removed
                    }
                    Ok(Some(_)) | Err(_) => Disconnected::Changed,
                },
            }
        }
        // A newer version's row, or one written by hand: how to remove it is unknown here, so
        // the other app is left as it is. The record is dropped only when the other app plainly
        // no longer has the connection, else kept (review questions app-shell#4 and Q21).
        None if unknown_row_gone(&record) => Disconnected::Gone,
        None => Disconnected::Unknown,
    };
    if matches!(outcome, Disconnected::Removed | Disconnected::Gone) {
        records.connections.retain(|r| r.id != id);
    }
    Ok(outcome)
}

/// How Undo ended.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum Undone {
    /// The file is as it was before Connect.
    Restored,
    /// The file changed since: nothing done.
    Changed,
}

/// Undoes the file connection `id` (R-3.6.77): restores the backup, or removes the file Connect
/// created, while the file has the hash Connect left.
///
/// # Errors
/// `notFound` for an unknown id; `invalid` for a command connection; `conflict` when the file is
/// read-only (nothing written); `io` errors.
pub fn undo(records: &mut Records, id: &str) -> Result<Undone, ApiError> {
    let record = find_record(records, id)?;
    let Some((_, path)) = file_target(&record) else {
        return Err(ApiError::invalid(
            "a command connection is undone by Disconnect",
        ));
    };
    let io = |e: std::io::Error| ApiError::io(e.to_string());
    let Some(written) = written_now(&record, &path) else {
        return Ok(Undone::Changed);
    };
    let now = std::fs::read(&written).ok().map(|b| sha256(&b));
    if now.is_none() || now != record.hash_after || !backup_holds(&record) {
        return Ok(Undone::Changed);
    }
    refuse_read_only(&written)?;
    if record.created {
        // The file at the link's end: a link Connect found dangling dangles again.
        std::fs::remove_file(&written).map_err(io)?;
        let made: Vec<PathBuf> = record.created_dirs.iter().map(PathBuf::from).collect();
        remove_empty_dirs(&made);
    } else {
        let backup = record
            .backup
            .as_deref()
            .map(PathBuf::from)
            .ok_or_else(|| ApiError::invalid("no backup"))?;
        let before = std::fs::read(&backup).map_err(io)?;
        write_atomic(&written, &before).map_err(io)?;
    }
    // The file holds again what the replaced connection wrote, so its record comes back.
    let at = records.connections.iter().position(|r| r.id == id);
    records.connections.retain(|r| r.id != id);
    if let Some(previous) = record.previous {
        let at = at
            .unwrap_or(records.connections.len())
            .min(records.connections.len());
        records.connections.insert(at, *previous);
    }
    Ok(Undone::Restored)
}

/// Drops the record `id` without touching the other app (R-3.6.77).
///
/// # Errors
/// `notFound` for an unknown id.
pub fn forget(records: &mut Records, id: &str) -> Result<(), ApiError> {
    find_record(records, id)?;
    records.connections.retain(|r| r.id != id);
    Ok(())
}

/// The setup for the user's own sandbox (R-3.6.80).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sandbox {
    /// The per-user copy on this computer.
    pub cli: Option<String>,
    /// The static builds' file names.
    pub static_builds: Vec<&'static str>,
    /// The vault's folder here.
    pub vault_folder: String,
    /// Where it is mounted.
    pub mount: &'static str,
    /// The server line inside.
    pub line: String,
    /// The agent's command or config block inside.
    pub setup: String,
    /// `command`, `json`, `toml` or `yaml`.
    pub setup_kind: &'static str,
}

/// The sandbox setup for `request` (R-3.6.80): the sandbox's own paths, the server named
/// `allmend`, the row's command or file block.
///
/// # Errors
/// As [`plan`].
pub fn sandbox(
    cli: Option<&Path>,
    request: &Request,
    vault: &VaultRef,
) -> Result<Sandbox, ApiError> {
    let (agent, target) = resolve(request)?;
    let server = Server::new(
        "allmend".into(),
        "allmend",
        SANDBOX_VAULT,
        &agent,
        request.read_only,
    );
    let (setup, setup_kind) = match target.and_then(|t| t.sandbox.map(|s| (t, s))) {
        Some((_, SandboxWay::Command(program, args))) => {
            let parts: Vec<String> = std::iter::once((*program).to_owned())
                .chain(server.expand(args))
                .collect();
            (quote_all(Os::Linux, &parts), "command")
        }
        Some((
            Target {
                way: Way::File(way),
                ..
            },
            SandboxWay::File,
        )) => (
            format::block(
                way.format,
                way.table,
                &server.name,
                &server.entry(way.entry),
            ),
            way.format.name(),
        ),
        _ => (server.generic_block(), "json"),
    };
    Ok(Sandbox {
        cli: cli.map(|p| p.display().to_string()),
        static_builds: STATIC_BUILDS.to_vec(),
        vault_folder: vault.root.display().to_string(),
        mount: SANDBOX_VAULT,
        line: quote_all(Os::Linux, &server.line()),
        setup,
        setup_kind,
    })
}

#[cfg(test)]
#[path = "engine_tests.rs"]
pub(super) mod tests;
