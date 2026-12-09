// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent presence (R-3.3.83): when an agent last used the vault on this device, kept in
//! `.allmend/local/agents/` as one small JSON file per agent.
//!
//! Presence is device state, like the sync status: it is under `.allmend/local/`, which no
//! listing, watcher, history or sync ever sees (R-3.3.1), so it is never synced, never in
//! history and never in a vault file a person reads. Losing it loses only "last used".

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::{ContentHash, Fs, FsError};
use crate::paths::{RESERVED_NAMES, VaultPath};

/// The presence folder under [`LOCAL_DIR`](super::LOCAL_DIR), the folder [`Fs::local_dir`] gives: one name, so
/// [`PRESENCE_DIR`] and the folder [`list`] reads never differ.
macro_rules! presence_subdir {
    () => {
        "agents"
    };
}

/// The folder of the presence files.
pub const PRESENCE_DIR: &str = concat!(vault_dir!(), "/local/", presence_subdir!());

/// The least time between two presence writes of one server after its first (R-3.3.83).
pub const PRESENCE_EVERY: SignedDuration = SignedDuration::from_secs(60);

/// The longest file stem a name keeps as it is; a longer one is cut and given a hash, so every
/// file name stays well under the 255 bytes filesystems allow.
const MAX_STEM: usize = 96;

/// One agent's presence on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    /// The agent's name, as in `agent:<name>`.
    pub name: String,
    /// When it was last seen: its client sent `initialized` or a request (R-3.3.83).
    pub last_seen: Timestamp,
    /// The MCP client's own name (`clientInfo.name`), when it gave one.
    pub client: Option<String>,
    /// Whether the server offers only the read tools.
    pub read_only: bool,
    /// The server's instance for claims (R-3.3.79).
    pub instance: Option<String>,
    /// How the writer reached the vault's folder (R-3.3.83): a local folder, or a FUSE or 9P
    /// mount, as in a container on Docker Desktop or a VM; `None` in a file written before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<Mount>,
}

/// How a process reached the vault's folder, from the file system it is on (R-3.3.83,
/// R-3.3.93): Linux tells FUSE (`VirtioFS`, gRPC FUSE, sshfs) and 9P (WSL 2, QEMU) apart from a
/// local disk; elsewhere it is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mount {
    /// Neither FUSE nor 9P (Linux): a disk of this machine's own, or a network file system.
    Local,
    /// A FUSE mount (`statfs` type 0x65735546): `VirtioFS`, gRPC FUSE, sshfs.
    Fuse,
    /// A 9P mount (type 0x01021997): WSL 2's Windows drives, QEMU's shared folders.
    #[serde(rename = "9p")]
    NineP,
    /// Not known: not Linux, or a kind a newer version wrote that this one doesn't know, so
    /// its presence still reads (R-3.3.83).
    #[serde(other)]
    Unknown,
}

impl Mount {
    /// Every kind, for the shells that list them (the UI decodes these names).
    pub const ALL: [Self; 4] = [Self::Local, Self::Fuse, Self::NineP, Self::Unknown];

    /// The kind for a `statfs` file system type (Linux). [`Mount::Local`] means only "not FUSE
    /// or 9P": NFS and SMB come out as `Local` too. That is not the metadata scan's "disk of this
    /// computer" (`local_fs_type` in [`super::scan`], an allow-list that leaves network file
    /// systems out), which decides whether change events are reported (R-3.6.87).
    #[must_use]
    pub fn from_fs_type(kind: u64) -> Self {
        match kind {
            0x6573_5546 => Self::Fuse,
            0x0102_1997 => Self::NineP,
            _ => Self::Local,
        }
    }

    /// Its name, as presence and the check write it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Fuse => "fuse",
            Self::NineP => "9p",
            Self::Unknown => "unknown",
        }
    }
}

/// How this process reaches the folder `path` (R-3.3.83): `statfs` on Linux and Android;
/// [`Mount::Unknown`] elsewhere, or when it fails.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[must_use]
pub fn mount_of(path: &std::path::Path) -> Mount {
    statfs_type(path).map_or(Mount::Unknown, Mount::from_fs_type)
}

/// The `statfs` file system type of the folder `path` (Linux, Android), `None` when it fails.
/// The one read of it: [`mount_of`] classifies it for presence, [`super::scan::events_reported`]
/// for the metadata scan.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn statfs_type(path: &std::path::Path) -> Option<u64> {
    rustix::fs::statfs(path).ok().map(|s| {
        #[allow(
            clippy::useless_conversion,
            clippy::unnecessary_cast,
            clippy::cast_sign_loss,
            clippy::cast_possible_wrap
        )]
        // the field's type differs per target (signed on some); the magic numbers are 32-bit
        let kind = (s.f_type as u64) & 0xFFFF_FFFF;
        kind
    })
}

/// How this process reaches the folder `path`: not known off Linux.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
#[must_use]
pub fn mount_of(_path: &std::path::Path) -> Mount {
    Mount::Unknown
}

/// How this process reaches the vault `fs` keeps: [`mount_of`] its local folder, `None` where
/// the storage is not one.
#[must_use]
pub fn mount_of_vault(fs: &dyn Fs) -> Option<Mount> {
    fs.local_dir()
        .and_then(|d| d.parent().and_then(std::path::Path::parent).map(mount_of))
}

/// The file of an agent's presence: `.allmend/local/agents/<stem>.json`, where the stem keeps
/// `a`–`z`, `0`–`9`, `-` and `_` and writes every other byte as `%XX`, so names differing only in
/// letter case or in characters a filesystem refuses get files of their own. A stem longer than
/// 96 bytes is cut and ends in `~` and 16 hex digits of the name's hash.
///
/// # Panics
/// Never: the stem is always a valid path segment.
#[must_use]
pub fn presence_path(name: &str) -> VaultPath {
    use std::fmt::Write as _;
    let mut stem = String::new();
    for b in name.bytes() {
        if b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_' {
            stem.push(char::from(b));
        } else {
            let _ = write!(stem, "%{b:02X}");
        }
    }
    // A Windows device name (`con`, `lpt1`) is no file name: its first letter is escaped.
    if stem.is_empty() || RESERVED_NAMES.contains(&stem.as_str()) {
        let first = stem
            .bytes()
            .next()
            .map_or(String::new(), |b| format!("%{b:02X}"));
        stem = format!("{first}{}", stem.get(1..).unwrap_or(""));
    }
    if stem.is_empty() {
        stem.push('%');
    }
    if stem.len() > MAX_STEM {
        // The stem is ASCII, so any byte is a boundary.
        let hash = ContentHash::of(name.as_bytes()).to_hex();
        stem = format!("{}~{}", &stem[..MAX_STEM - 17], &hash[..16]);
    }
    #[allow(clippy::expect_used)] // the stem holds only portable ASCII and is never empty
    VaultPath::new(&format!("{PRESENCE_DIR}/{stem}.json")).expect("a portable presence path")
}

/// Writes an agent's presence (atomically, replacing the last one).
///
/// # Errors
/// Storage errors.
pub fn record(fs: &dyn Fs, presence: &Presence) -> Result<(), FsError> {
    // Serialising plain strings, a bool and a timestamp cannot fail.
    let json = serde_json::to_vec(presence).unwrap_or_default();
    fs.write_atomic(&presence_path(&presence.name), &json)
}

/// Reads an agent's presence; `None` when there is none, or the file is not one (a damaged
/// file is only a lost "last used", never an error).
///
/// # Errors
/// Storage errors.
pub fn read(fs: &dyn Fs, name: &str) -> Result<Option<Presence>, FsError> {
    Ok(fs
        .read(&presence_path(name))?
        .and_then(|bytes| serde_json::from_slice::<Presence>(&bytes).ok())
        .filter(|p| p.name == name))
}

/// Every agent's presence on this device (R-3.3.83, R-3.3.88): each file in the presence folder
/// that holds one and is that agent's own file, by name. Empty where the storage is not a local
/// folder (the web) or the folder can't be read: presence is only "last used", never an error.
#[must_use]
pub fn list(fs: &dyn Fs) -> Vec<Presence> {
    let Some(local) = fs.local_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(local.join(presence_subdir!())) else {
        return Vec::new();
    };
    let mut out: Vec<Presence> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| {
            std::path::Path::new(name)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .filter_map(|name| VaultPath::new(&format!("{PRESENCE_DIR}/{name}")).ok())
        .filter_map(|path| {
            let bytes = fs.read(&path).ok()??;
            let p = serde_json::from_slice::<Presence>(&bytes).ok()?;
            (presence_path(&p.name) == path).then_some(p)
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Whether a server that last wrote its presence at `last` writes it again at `now`: always
/// the first time, then once [`PRESENCE_EVERY`] has passed (R-3.3.83). A clock that went back
/// writes again, so presence never sticks in the future.
#[must_use]
pub fn due(last: Option<Timestamp>, now: Timestamp) -> bool {
    last.is_none_or(|last| now < last || now.duration_since(last) >= PRESENCE_EVERY)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use proptest::prelude::*;

    use super::*;
    use crate::vault::{MemoryFs, is_local};

    fn presence(name: &str) -> Presence {
        Presence {
            name: name.to_owned(),
            last_seen: "2026-11-29T10:00:00Z".parse().unwrap(),
            client: Some("claude-code".to_owned()),
            read_only: false,
            instance: Some("mcp-1".to_owned()),
            mount: Some(Mount::NineP),
        }
    }

    #[test]
    fn r_3_3_83_presence_round_trips_under_the_local_folder() {
        let fs = MemoryFs::new();
        assert_eq!(read(&fs, "claude").unwrap(), None);
        record(&fs, &presence("claude")).unwrap();
        assert_eq!(read(&fs, "claude").unwrap(), Some(presence("claude")));
        assert_eq!(
            presence_path("claude").as_str(),
            ".allmend/local/agents/claude.json"
        );
        // Never in a listing, so never synced, watched or in history (R-3.3.1).
        assert!(fs.list().unwrap().files.is_empty(), "presence listed");
        // A Windows device name and an upper-case letter still get a file each.
        assert_eq!(
            presence_path("con").as_str(),
            ".allmend/local/agents/%63on.json"
        );
        assert_eq!(
            presence_path("Claude").as_str(),
            ".allmend/local/agents/%43laude.json"
        );
    }

    #[test]
    fn r_3_3_83_mount_is_written_by_name_and_optional() {
        let json = serde_json::to_string(&presence("claude")).unwrap();
        assert!(json.contains(r#""mount":"9p""#), "{json}");
        // A file written before the field: no mount, still presence.
        let old = r#"{"name":"claude","last_seen":"2026-11-29T10:00:00Z","client":null,"read_only":false,"instance":null}"#;
        let p: Presence = serde_json::from_str(old).unwrap();
        assert_eq!(p.mount, None);
        assert_eq!(Mount::from_fs_type(0x6573_5546), Mount::Fuse);
        assert_eq!(Mount::from_fs_type(0x0102_1997), Mount::NineP);
        assert_eq!(Mount::from_fs_type(0xEF53), Mount::Local);
        // Fails to compile when a kind is added, so `ALL` is updated with it.
        let every = |m: Mount| match m {
            Mount::Local | Mount::Fuse | Mount::NineP | Mount::Unknown => (),
        };
        for m in Mount::ALL {
            every(m);
            let text = serde_json::to_string(&m).unwrap();
            assert_eq!(text, format!("\"{}\"", m.as_str()));
        }
    }

    #[test]
    fn r_3_3_83_a_mount_a_newer_version_wrote_reads_as_unknown() {
        // Presence is written by whichever `allmend` runs, in a sandbox often another version
        // than the app's: a kind this version doesn't know still leaves the agent present.
        let newer = r#"{"name":"claude","last_seen":"2026-11-29T10:00:00Z","client":null,"read_only":false,"instance":null,"mount":"smb"}"#;
        let p: Presence = serde_json::from_str(newer).unwrap();
        assert_eq!(p.mount, Some(Mount::Unknown));
    }

    #[test]
    fn r_3_3_83_a_local_vault_is_on_a_local_mount_here() {
        let dir = tempfile::tempdir().unwrap();
        let fs = crate::vault::NativeFs::new(dir.path());
        let mount = mount_of_vault(&fs).unwrap();
        if cfg!(target_os = "linux") {
            // The test's temporary folder is on this machine's own disk (or tmpfs).
            assert_eq!(mount, Mount::Local);
        } else {
            assert_eq!(mount, Mount::Unknown);
        }
        assert_eq!(mount_of_vault(&MemoryFs::new()), None);
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn statfs_type_reads_a_folder_s_32_bit_type_and_none_for_a_missing_one() {
        let dir = tempfile::tempdir().unwrap();
        let kind = statfs_type(dir.path()).unwrap();
        assert!(kind <= 0xFFFF_FFFF && kind != 0, "{kind:#x}");
        assert_eq!(
            statfs_type(std::path::Path::new("/no/such/folder/anywhere")),
            None
        );
    }

    #[test]
    fn the_listed_folder_is_the_presence_folder() {
        // `list` reads the folder `record` writes to, both derived from PRESENCE_DIR.
        assert_eq!(
            format!("{}/{}", crate::vault::LOCAL_DIR, presence_subdir!()),
            PRESENCE_DIR
        );
    }

    #[test]
    fn r_3_3_83_a_damaged_or_foreign_file_is_no_presence() {
        let fs = MemoryFs::new();
        fs.write_atomic(&presence_path("claude"), b"{not json")
            .unwrap();
        assert_eq!(read(&fs, "claude").unwrap(), None);
        record(&fs, &presence("Claude")).unwrap();
        assert_eq!(read(&fs, "claude").unwrap(), None, "another agent's file");
    }

    #[test]
    fn r_3_3_88_presence_is_listed_from_a_local_folder_only() {
        // R-3.3.88: the Agents page lists every agent with presence on this device; a file that
        // isn't one, or is another name's, is left out; storage without a local folder lists none.
        let dir = tempfile::tempdir().unwrap();
        let fs = crate::vault::NativeFs::new(dir.path());
        assert_eq!(list(&fs), []);
        record(&fs, &presence("claude")).unwrap();
        record(&fs, &presence("Bot two")).unwrap();
        fs.write_atomic(&presence_path("broken"), b"{").unwrap();
        // A copy of claude's file under another name is not claude's presence twice.
        let copied = fs.read(&presence_path("claude")).unwrap().unwrap();
        fs.write_atomic(&presence_path("impostor"), &copied)
            .unwrap();
        let names: Vec<String> = list(&fs).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Bot two", "claude"]);
        let memory = MemoryFs::new();
        record(&memory, &presence("claude")).unwrap();
        assert_eq!(list(&memory), []);
    }

    #[test]
    fn r_3_3_83_writes_first_then_once_a_minute() {
        let t: Timestamp = "2026-11-29T10:00:00Z".parse().unwrap();
        assert!(due(None, t));
        assert!(!due(Some(t), t));
        assert!(!due(Some(t), t + SignedDuration::from_secs(59)));
        assert!(due(Some(t), t + SignedDuration::from_secs(60)));
        assert!(
            due(Some(t), t - SignedDuration::from_secs(1)),
            "clock went back"
        );
    }

    proptest! {
        // R-3.3.83: every agent name gets a portable file of its own under the local folder.
        #[test]
        fn presence_paths_are_local_portable_and_distinct(a in "\\PC{1,140}", b in "\\PC{1,140}") {
            let (pa, pb) = (presence_path(&a), presence_path(&b));
            prop_assert!(is_local(pa.as_str()));
            prop_assert!(pa.as_str().rsplit('/').next().unwrap().len() <= MAX_STEM + 5);
            if a != b {
                prop_assert_ne!(pa.as_str().to_lowercase(), pb.as_str().to_lowercase());
            }
        }

        // R-3.3.83: a write is never more often than once a minute, and never skipped longer.
        #[test]
        fn due_is_at_most_once_a_minute(steps in prop::collection::vec(0i64..200, 1..50)) {
            let mut now: Timestamp = "2026-11-29T10:00:00Z".parse().unwrap();
            let mut last = None;
            for s in steps {
                now += SignedDuration::from_secs(s);
                let d = due(last, now);
                if let Some(l) = last {
                    prop_assert_eq!(d, now.duration_since(l) >= PRESENCE_EVERY);
                }
                if d { last = Some(now); }
            }
        }
    }
}
