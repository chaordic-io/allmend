// SPDX-License-Identifier: AGPL-3.0-or-later
//! The device stamp (R-3.3.115, R-3.3.116) and `.allmend/.gitignore` (R-3.3.117), on real
//! folders.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::Path;
use std::sync::Arc;

use jiff::Timestamp;
use proptest::prelude::*;

use super::*;
use crate::history::Actor;
use crate::ids::SeededIdGen;
use crate::vault::{
    CASE_RENAME_RECORD, GITIGNORE_PATH, ManualClock, NativeFs, NewContent, Vault, VaultConfig,
    VaultEnv,
};

const HERE: &str = "0123456789abcdef0123456789abcdef";
const THERE: &str = "fedcba9876543210fedcba9876543210";

fn env() -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2026-12-03T10:00:00Z".parse::<Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(7)),
    }
}

fn device(id: &str) -> DeviceId {
    DeviceId::parse(id).unwrap()
}

fn fs_as(root: &Path, id: Option<&str>) -> Arc<NativeFs> {
    Arc::new(NativeFs::new(root).with_device(id.map(device).as_ref()))
}

fn init(root: &Path, id: Option<&str>) -> Vault {
    Vault::init(
        fs_as(root, id),
        VaultConfig::new("V", "UTC"),
        &Actor::Cli,
        env(),
    )
    .unwrap()
}

/// The folder `.allmend/local/` of a vault at `root`.
fn local_folder(root: &Path) -> PathBuf {
    let mut out = root.to_path_buf();
    out.extend(crate::vault::fs::LOCAL_DIR.split('/'));
    out
}

fn stamp_of(root: &Path) -> Option<DeviceId> {
    std::fs::read(local_folder(root).join("device.json"))
        .ok()
        .and_then(|b| parse_stamp(&b))
}

/// Every file under `dir`, relative, with its bytes.
fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries {
            let e = e.unwrap();
            let name = format!("{prefix}{}", e.file_name().to_string_lossy());
            if e.file_type().unwrap().is_dir() {
                walk(&e.path(), &format!("{name}/"), out);
            } else {
                out.push((name, std::fs::read(e.path()).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out.sort();
    out
}

/// A stopped case rename's record in the vault at `root`, as R-3.3.5 leaves it: its bytes and
/// where it is.
fn stopped_case_rename(root: &Path) -> (&'static [u8], PathBuf) {
    let record = br#"{"from":"x.md","to":"X.md","temp":"x.md.allmend-tmp-1"}"#;
    let at = root.join(CASE_RENAME_RECORD.replace('/', std::path::MAIN_SEPARATOR_STR));
    std::fs::write(&at, record).unwrap();
    (record, at)
}

proptest! {
    /// R-3.3.115: a device id reads back as written, and nothing else reads as one.
    #[test]
    fn r_3_3_115_device_ids_round_trip(id in "[0-9a-f]{32}", other in "\\PC{0,40}") {
        let d = DeviceId::parse(&id).unwrap();
        prop_assert_eq!(d.as_str(), id.as_str());
        prop_assert_eq!(parse_stamp(&stamp_bytes(&d)), Some(d.clone()));
        prop_assert_eq!(d.short(), &id[..8]);
        let is_id = other.trim().len() == 32
            && other.trim().bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        prop_assert_eq!(DeviceId::parse(&other).is_some(), is_id);
    }
}

#[test]
fn r_3_3_115_random_devices_differ() {
    let a = DeviceId::random().unwrap();
    let b = DeviceId::random().unwrap();
    assert_ne!(a, b);
    assert!(DeviceId::parse(a.as_str()).is_some());
}

#[test]
fn r_3_3_115_the_user_device_file_is_in_the_local_data_folder() {
    let env = |vars: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        }
    };
    let path = user_device_file(env(&[
        ("XDG_DATA_HOME", "/data"),
        ("HOME", "/h"),
        ("LOCALAPPDATA", "C:\\Local"),
    ]))
    .unwrap();
    let expected = if cfg!(windows) {
        PathBuf::from("C:\\Local")
            .join("allmend")
            .join("device.json")
    } else if cfg!(target_vendor = "apple") {
        PathBuf::from("/h/Library/Application Support/allmend/device.json")
    } else {
        PathBuf::from("/data/allmend/device.json")
    };
    assert_eq!(path, expected);
    if !cfg!(windows) && !cfg!(target_vendor = "apple") {
        // An empty XDG_DATA_HOME falls back to ~/.local/share.
        let path = user_device_file(env(&[("XDG_DATA_HOME", ""), ("HOME", "/h")])).unwrap();
        assert_eq!(path, PathBuf::from("/h/.local/share/allmend/device.json"));
    }
    assert_eq!(user_device_file(env(&[])), None);
}

#[test]
fn r_3_3_115_the_user_device_is_made_once_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a").join("device.json");
    assert_eq!(read_user_device(&path).unwrap(), None);
    let first = ensure_user_device(&path).unwrap();
    assert_eq!(ensure_user_device(&path).unwrap(), first);
    assert_eq!(read_user_device(&path).unwrap(), Some(first.clone()));
    // A damaged file is replaced by a new device.
    std::fs::write(&path, b"{not json").unwrap();
    let second = ensure_user_device(&path).unwrap();
    assert_ne!(second, first);
    assert_eq!(read_user_device(&path).unwrap(), Some(second));
}

#[test]
fn r_3_3_115_starts_at_once_agree_on_one_device() {
    // Many first starts at the same moment: every one returns the same device, the one in the
    // file, and no temporary file is left behind.
    for _ in 0..20 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("allmend").join("device.json");
        let barrier = std::sync::Barrier::new(8);
        let ids: Vec<DeviceId> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        barrier.wait();
                        ensure_user_device(&path).unwrap()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let stored = read_user_device(&path).unwrap().unwrap();
        assert!(ids.iter().all(|d| *d == stored), "{ids:?}");
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["device.json"]);
    }
}

#[test]
fn r_3_3_115_a_device_file_being_written_is_never_read_half() {
    // The loser of a race finds the winner's file whole, never empty: an empty file (a start
    // that died between creating and writing it, as the old way could leave) holds no device
    // and is replaced.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("device.json");
    std::fs::write(&path, b"").unwrap();
    let made = ensure_user_device(&path).unwrap();
    assert_eq!(read_user_device(&path).unwrap(), Some(made.clone()));
    assert_eq!(ensure_user_device(&path).unwrap(), made);
}

#[test]
fn r_3_3_115_init_and_open_stamp_the_vault_with_their_device() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    assert_eq!(stamp_of(dir.path()), Some(device(HERE)));
    // Opened again on the same device: nothing is set aside.
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert_eq!(vault.foreign(), None);
    assert!(
        vault.open_warnings().is_empty(),
        "{:?}",
        vault.open_warnings()
    );
}

#[test]
fn r_3_3_115_a_writer_without_a_device_never_stamps_or_moves_anything() {
    // A sandbox's CLI, which does not share the computer's data folder.
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    let before = tree(&local_folder(dir.path()));
    let vault = Vault::open(fs_as(dir.path(), None), env()).unwrap();
    assert_eq!(vault.foreign(), None);
    let stamp = ("device.json".to_owned(), stamp_bytes(&device(HERE)));
    assert!(tree(&local_folder(dir.path())).contains(&stamp));
    assert!(before.contains(&stamp));
}

#[test]
fn r_3_3_115_a_vault_without_a_stamp_takes_this_device() {
    // A vault made before stamps, or by a writer without a device.
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), None);
    assert_eq!(stamp_of(dir.path()), None);
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert_eq!(vault.foreign(), None);
    assert_eq!(stamp_of(dir.path()), Some(device(HERE)));
    // An unreadable stamp is replaced the same way, nothing set aside.
    std::fs::write(local_folder(dir.path()).join("device.json"), b"garbage").unwrap();
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert_eq!(vault.foreign(), None);
    assert_eq!(stamp_of(dir.path()), Some(device(HERE)));
}

#[test]
fn r_3_3_116_state_from_another_device_is_noticed_and_nothing_moves_or_is_lost() {
    let dir = tempfile::tempdir().unwrap();
    let vault = init(dir.path(), Some(THERE));
    vault
        .write(
            &VaultPath::new("a.md").unwrap(),
            None,
            &NewContent::Text("from there\n".into()),
            &Actor::Cli,
        )
        .unwrap();
    drop(vault);
    // The other computer's lock folder and a stopped case rename came along with the sync.
    let lock = local_folder(dir.path()).join("write.lock.d");
    std::fs::create_dir_all(&lock).unwrap();
    std::fs::write(
        lock.join("owner-elsewhere.json"),
        format!(r#"{{"token":"elsewhere","pid":1,"kernel":"k","device":"{THERE}","beat":3}}"#),
    )
    .unwrap();
    let (record, record_at) = stopped_case_rename(dir.path());
    let before: Vec<_> = tree(&local_folder(dir.path()))
        .into_iter()
        .filter(|(n, _)| {
            !n.starts_with("write.lock") && n != "device.json" && n != "case-rename.json"
        })
        .collect();

    let started = std::time::Instant::now();
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    // The other device's lock record did not hold the open up for the lease.
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(
        vault.foreign(),
        Some(&Foreign {
            from_device: THERE[..8].to_owned()
        })
    );
    assert!(
        vault.open_warnings().is_empty(),
        "{:?}",
        vault.open_warnings()
    );
    assert_eq!(stamp_of(dir.path()), Some(device(HERE)));
    // Nothing moved: a sync tool would carry a move to the other computer's live folder.
    let after = tree(&local_folder(dir.path()));
    for entry in &before {
        assert!(after.contains(entry), "{} gone or changed", entry.0);
    }
    // The case-rename record is the other computer's: kept under another name, not acted on.
    assert!(!record_at.exists());
    assert!(after.contains(&(
        format!("case-rename.from-{}.json", &THERE[..8]),
        record.to_vec()
    )));
    assert!(
        after.iter().all(|(n, _)| !n.contains("owner-elsewhere")),
        "{after:?}"
    );
    assert_eq!(
        std::fs::read(dir.path().join("a.md")).unwrap(),
        b"from there\n"
    );
    // The next open on this device finds its own stamp.
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert_eq!(vault.foreign(), None);
}

#[test]
fn r_3_3_117_gitignore_is_written_at_init_and_open_and_an_existing_one_kept() {
    let dir = tempfile::tempdir().unwrap();
    let vault = init(dir.path(), Some(HERE));
    let path = dir.path().join(".allmend").join(".gitignore");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.lines().any(|l| l == "/local/"), "{text}");
    // Recorded as a change, as every vault file is.
    assert!(
        vault
            .history()
            .list(&crate::history::ChangeFilter::default())
            .unwrap()
            .iter()
            .any(|c| c.path.as_str() == GITIGNORE_PATH)
    );
    // Removed, it comes back at the next open.
    std::fs::remove_file(&path).unwrap();
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert!(path.exists());
    assert!(vault.ensure_gitignore().unwrap().is_none());
    // One the person wrote is left as it is.
    std::fs::write(&path, "# mine\n").unwrap();
    Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# mine\n");
}

#[test]
fn r_3_3_117_a_viewer_s_synced_vault_gets_no_gitignore_at_open() {
    // R-3.3.117: written at open only where the member may write (as R-3.3.72's refresh); a
    // viewer's device would record a write the server refuses. An editor's gets one.
    use crate::sync::{MemberRole, SyncState};
    for (role, written) in [(MemberRole::Viewer, false), (MemberRole::Editor, true)] {
        let dir = tempfile::tempdir().unwrap();
        drop(init(dir.path(), Some(HERE)));
        let fs = fs_as(dir.path(), Some(HERE));
        let mut state = SyncState::load(fs.as_ref()).unwrap();
        state.role = Some(role);
        state.save(fs.as_ref()).unwrap();
        let path = dir.path().join(".allmend").join(".gitignore");
        std::fs::remove_file(&path).unwrap();
        let vault = Vault::open(fs, env()).unwrap();
        assert_eq!(path.exists(), written, "{role:?}");
        if !written {
            assert!(vault.ensure_gitignore().unwrap().is_none());
            assert!(!path.exists());
        }
    }
}

#[test]
fn r_3_3_117_storage_that_is_no_local_folder_gets_no_gitignore_at_open() {
    let fs = Arc::new(crate::vault::MemoryFs::new());
    fs.write_atomic(
        &VaultPath::new(crate::vault::CONFIG_PATH).unwrap(),
        b"name = \"V\"\n",
    )
    .unwrap();
    Vault::open(fs.clone(), env()).unwrap();
    assert!(!fs.exists(&VaultPath::new(GITIGNORE_PATH).unwrap()).unwrap());
}

#[test]
fn r_3_3_116_a_second_foreign_case_rename_record_is_kept_beside_the_first() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    let record_at = dir
        .path()
        .join(CASE_RENAME_RECORD.replace('/', std::path::MAIN_SEPARATOR_STR));
    for (n, body) in [b"{\"one\":1}".as_slice(), b"{\"two\":2}".as_slice()]
        .iter()
        .enumerate()
    {
        std::fs::write(
            local_folder(dir.path()).join("device.json"),
            stamp_bytes(&device(THERE)),
        )
        .unwrap();
        std::fs::write(&record_at, body).unwrap();
        let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
        assert!(vault.foreign().is_some(), "round {n}");
    }
    let local = tree(&local_folder(dir.path()));
    assert!(local.contains(&(
        "case-rename.from-fedcba98.json".to_owned(),
        b"{\"one\":1}".to_vec()
    )));
    assert!(local.contains(&(
        "case-rename.from-fedcba98-2.json".to_owned(),
        b"{\"two\":2}".to_vec()
    )));
}

#[test]
fn r_3_3_116_an_up_to_date_stamp_is_read_without_the_lock() {
    // Regression: every open with a device took the write lock to read its own stamp, so a
    // read-only command waited on a writer and failed on storage it could not write.
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    // The first open compacts history, which writes; the next is not due for a day (R-3.3.12).
    Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    let local = local_folder(dir.path());
    let lock_file = local.join("write.lock");
    let lock_dir = local.join("write.lock.d");
    let _ = std::fs::remove_file(&lock_file);
    let stamp = tree(&local);
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert!(
        vault.open_warnings().is_empty(),
        "{:?}",
        vault.open_warnings()
    );
    assert!(!lock_file.exists() && !lock_dir.exists());
    assert_eq!(tree(&local), stamp);
}

#[cfg(unix)]
#[test]
fn r_3_3_116_an_up_to_date_vault_whose_local_folder_is_read_only_opens_without_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    let local = local_folder(dir.path());
    let vault = open_read_only(dir.path(), &local);
    assert_eq!(vault.device_error().map(ToString::to_string), None);
    assert!(
        vault.open_warnings().is_empty(),
        "{:?}",
        vault.open_warnings()
    );
}

/// The vault at `root` opened on this device while `folder` cannot be written.
#[cfg(unix)]
fn open_read_only(root: &Path, folder: &Path) -> Vault {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let opened = Vault::open(fs_as(root, Some(HERE)), env());
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    opened.unwrap()
}

/// The one warning a failed device check or `.gitignore` write gives (E9).
fn assert_one_device_warning(vault: &Vault) {
    assert!(vault.device_error().is_some());
    let warnings = vault.open_warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with(
            "checking which computer `.allmend/local` belongs to, or writing `.allmend/.gitignore`, failed; the next open tries again: "
        ),
        "{warnings:?}"
    );
}

#[cfg(unix)]
#[test]
fn r_3_3_116_a_stamp_that_cannot_be_written_is_one_warning_and_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    let local = local_folder(dir.path());
    // Another computer's stamp, in a folder this account cannot write.
    std::fs::write(local.join("device.json"), stamp_bytes(&device(THERE))).unwrap();
    let vault = open_read_only(dir.path(), &local);
    assert_one_device_warning(&vault);
    assert_eq!(vault.foreign(), None);
    // The stamp is as it was, so the next open tries again, and then settles it.
    assert_eq!(stamp_of(dir.path()), Some(device(THERE)));
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert!(
        vault.open_warnings().is_empty(),
        "{:?}",
        vault.open_warnings()
    );
    assert!(vault.foreign().is_some());
    assert_eq!(stamp_of(dir.path()), Some(device(HERE)));
}

#[test]
fn r_3_3_116_a_stamp_that_cannot_be_read_is_one_warning_and_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    let stamp = local_folder(dir.path()).join("device.json");
    std::fs::remove_file(&stamp).unwrap();
    std::fs::create_dir(&stamp).unwrap();
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert_one_device_warning(&vault);
    assert!(stamp.is_dir());
}

#[cfg(unix)]
#[test]
fn r_3_3_117_a_gitignore_that_cannot_be_written_is_one_warning_and_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    let path = dir.path().join(".allmend").join(".gitignore");
    std::fs::remove_file(&path).unwrap();
    let folder = dir.path().join(".allmend");
    let vault = open_read_only(dir.path(), &folder);
    assert_one_device_warning(&vault);
    assert!(!path.exists());
    let vault = Vault::open(fs_as(dir.path(), Some(HERE)), env()).unwrap();
    assert!(
        vault.open_warnings().is_empty(),
        "{:?}",
        vault.open_warnings()
    );
    assert!(path.exists());
}

/// A vault folder written by the device `id` on `computer`.
fn fs_on(root: &Path, id: &str, computer: Computer) -> Arc<NativeFs> {
    Arc::new(
        NativeFs::new(root)
            .with_device(Some(&device(id)))
            .with_computer(Some(computer)),
    )
}

fn stamp_json(root: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(local_folder(root).join("device.json")).unwrap()).unwrap()
}

#[test]
fn r_3_3_116_another_account_of_this_computer_is_not_another_computer() {
    // Regression (review question 24): two user accounts of one computer sharing a vault
    // folder took each other's stamp for another computer's, so the notice showed on every
    // switch and a case-rename record the other account was recovering was set aside.
    let dir = tempfile::tempdir().unwrap();
    let pc = Computer::new(Some("4c4c4544-0042"), Some("FAMILY-PC"));
    drop(
        Vault::init(
            fs_on(dir.path(), THERE, pc.clone()),
            VaultConfig::new("V", "UTC"),
            &Actor::Cli,
            env(),
        )
        .unwrap(),
    );
    let (record, record_at) = stopped_case_rename(dir.path());
    let stamp_before = std::fs::read(local_folder(dir.path()).join("device.json")).unwrap();
    let vault = Vault::open(fs_on(dir.path(), HERE, pc.clone()), env()).unwrap();
    assert_eq!(vault.foreign(), None);
    // The stamp stays the other account's, and the case-rename record is this computer's:
    // taken up by the open as its own (R-3.3.5), never set aside.
    assert_eq!(
        std::fs::read(local_folder(dir.path()).join("device.json")).unwrap(),
        stamp_before
    );
    assert!(
        tree(&local_folder(dir.path()))
            .iter()
            .all(|(n, _)| !n.starts_with("case-rename.from-")),
        "set aside"
    );
    // Another computer, by its machine, is still another computer.
    let elsewhere = Computer::new(Some("other-machine"), Some("LAPTOP-7Q2"));
    std::fs::write(&record_at, record).unwrap();
    let vault = Vault::open(fs_on(dir.path(), HERE, elsewhere.clone()), env()).unwrap();
    assert_eq!(
        vault.foreign().map(|f| f.from_device.as_str()),
        Some(&THERE[..8])
    );
    assert!(!record_at.exists());
    let stamp = stamp_json(dir.path());
    assert_eq!(stamp["device"], HERE);
    assert_eq!(stamp["machine"], elsewhere.machine().unwrap());
    // The names of both computers are kept, this one's last.
    assert_eq!(
        stamp["names"],
        serde_json::json!(["FAMILY-PC", "LAPTOP-7Q2"])
    );
    assert_eq!(vault.computer_names(), ["FAMILY-PC", "LAPTOP-7Q2"]);
}

#[test]
fn r_3_3_116_without_a_machine_id_another_device_is_another_computer_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let nameless = Computer::new(None, Some("PC1"));
    drop(
        Vault::init(
            fs_on(dir.path(), THERE, nameless.clone()),
            VaultConfig::new("V", "UTC"),
            &Actor::Cli,
            env(),
        )
        .unwrap(),
    );
    let vault = Vault::open(fs_on(dir.path(), HERE, nameless), env()).unwrap();
    assert!(vault.foreign().is_some());
    assert_eq!(stamp_json(dir.path()).get("machine"), None);
}

#[test]
fn r_3_3_116_an_own_stamp_learns_this_computer_once() {
    // A stamp written before machines and names were recorded gets them at the next open,
    // without a notice, and is not written again after.
    let dir = tempfile::tempdir().unwrap();
    init(dir.path(), Some(HERE));
    assert_eq!(
        stamp_json(dir.path()),
        serde_json::json!({ "device": HERE })
    );
    let pc = Computer::new(Some("m-1"), Some("pc1.example.org"));
    let vault = Vault::open(fs_on(dir.path(), HERE, pc.clone()), env()).unwrap();
    assert_eq!(vault.foreign(), None);
    let stamp = stamp_json(dir.path());
    assert_eq!(stamp["machine"], pc.machine().unwrap());
    assert_eq!(stamp["names"], serde_json::json!(["pc1"]));
    let path = local_folder(dir.path()).join("device.json");
    let written = std::fs::metadata(&path).unwrap().modified().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    Vault::open(fs_on(dir.path(), HERE, pc), env()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        written
    );
}

#[test]
fn r_3_3_116_the_machine_id_is_kept_only_hashed_and_names_are_computer_names() {
    let a = Computer::new(Some(" 4c4c4544-0042\n"), Some("Annas-MacBook.local"));
    assert_eq!(
        a,
        Computer::new(Some("4c4c4544-0042"), Some("Annas-MacBook"))
    );
    let machine = a.machine().unwrap();
    assert_eq!(machine.len(), 32);
    assert!(!machine.contains("4c4c4544"));
    assert_ne!(Computer::new(Some("other"), None).machine(), a.machine());
    assert_eq!(a.name(), Some("Annas-MacBook"));
    // No id (an empty file, systemd's first-boot placeholder) is none.
    assert_eq!(Computer::new(Some(""), None).machine(), None);
    assert_eq!(Computer::new(Some("uninitialized\n"), None).machine(), None);
    // A name OneDrive could not put in a file name is none.
    assert_eq!(Computer::new(None, Some("Anna's Mac")).name(), None);
}

#[test]
fn r_3_3_116_machine_ids_are_read_from_what_the_system_prints() {
    let ioreg = "+-o MacBookPro18,3  <class IOPlatformExpertDevice>\n    {\n      \"IOPlatformSerialNumber\" = \"C02X\"\n      \"IOPlatformUUID\" = \"8D6A2F10-1C2B-5E7D-9A3B-0F1E2D3C4B5A\"\n    }\n";
    assert_eq!(
        parse_ioreg(ioreg),
        Some("8D6A2F10-1C2B-5E7D-9A3B-0F1E2D3C4B5A")
    );
    assert_eq!(parse_ioreg("nothing\n"), None);
    let reg = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Cryptography\r\n    MachineGuid    REG_SZ    6f1c2d3e-4b5a-6978-8a9b-0c1d2e3f4a5b\r\n\r\n";
    assert_eq!(
        parse_reg_query(reg),
        Some("6f1c2d3e-4b5a-6978-8a9b-0c1d2e3f4a5b")
    );
    assert_eq!(
        parse_reg_query("    MachineGuid    REG_DWORD    0x1\r\n"),
        None
    );
    // Read once per process, the same each time.
    assert_eq!(this_computer(), this_computer());
}

proptest! {
    /// R-3.1.86: a stamp keeps each computer name once (any case, the latest), this
    /// computer's last, and at most `MAX_NAMES`, the latest.
    #[test]
    fn r_3_1_86_stamp_names_are_kept_once_and_bounded(
        names in proptest::collection::vec("[A-Za-z0-9-]{1,10}|[^A-Za-z0-9-]{1,4}", 0..30),
        name in proptest::option::of("[A-Za-z0-9-]{1,10}"),
    ) {
        let out = computer::with_name(&names, name.as_deref());
        prop_assert!(out.len() <= MAX_NAMES);
        prop_assert!(out.iter().all(|n| is_computer_name(n)));
        if let Some(name) = &name {
            prop_assert_eq!(out.last(), Some(name));
        }
        for n in &out {
            prop_assert_eq!(out.iter().filter(|m| m.eq_ignore_ascii_case(n)).count(), 1);
        }
        // Every kept name was given, in the order given.
        let given: Vec<&String> = names.iter().chain(name.iter()).collect();
        let mut at = 0;
        for n in &out {
            let found = given[at..].iter().position(|g| *g == n);
            prop_assert!(found.is_some(), "{} out of order", n);
            at += found.unwrap_or(0) + 1;
        }
    }
}
