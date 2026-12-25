// SPDX-License-Identifier: AGPL-3.0-or-later
//! The accounts store (R-3.3.61, R-3.4.32): the keychain first, the owner-only file without one,
//! `accounts.json` beside it.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::sync::Mutex;

use super::*;

/// A keychain in memory that can be switched off, as a locked or missing one answers (also the
/// agent tokens' tests', `agents/tests.rs`).
#[derive(Default)]
pub(super) struct MemoryKeychain {
    pub(super) secrets: Mutex<BTreeMap<String, String>>,
    pub(super) broken: std::sync::atomic::AtomicBool,
    /// Refuses to delete an agent token's secret only, as a keychain that stops answering
    /// after the device's sign-in was forgotten.
    pub(super) agent_deletes_broken: std::sync::atomic::AtomicBool,
}

impl MemoryKeychain {
    fn works(&self) -> bool {
        !self.broken.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl Keychain for MemoryKeychain {
    fn get(&self, server: &str) -> Option<String> {
        self.works()
            .then(|| self.secrets.lock().unwrap().get(server).cloned())
            .flatten()
    }
    fn set(&self, server: &str, secret: &str) -> bool {
        self.works() && {
            self.secrets
                .lock()
                .unwrap()
                .insert(server.to_owned(), secret.to_owned());
            true
        }
    }
    fn delete(&self, server: &str) -> bool {
        let agent_refused = server.contains(" agent:")
            && self
                .agent_deletes_broken
                .load(std::sync::atomic::Ordering::SeqCst);
        self.works() && !agent_refused && {
            self.secrets.lock().unwrap().remove(server);
            true
        }
    }
}

const SERVER: &str = "https://sync.example.org";

fn creds(token: &str) -> Credentials {
    Credentials {
        token: token.to_owned(),
        device_id: "dev1".to_owned(),
        device_name: "laptop".to_owned(),
    }
}

/// R-3.4.28, E7: the token never shows in debug output.
#[test]
fn r_3_4_28_credentials_keep_the_token_out_of_debug_output() {
    let text = format!("{:?}", creds("vlt_dev_secret"));
    assert!(!text.contains("vlt_dev_secret"), "{text}");
    assert!(text.contains("laptop"), "{text}");
}

/// R-3.3.61: without a keychain the token goes to the user's file, its owner's only; rewriting a
/// longer file leaves no old bytes behind; removing it removes it from the file.
#[test]
fn r_3_3_61_without_a_keychain_the_token_goes_to_the_owner_only_file() {
    let dir = tempfile::tempdir().unwrap();
    let store = AccountStore::new(None, Some(dir.path().join("allmend")));
    let path = dir.path().join("allmend").join(CREDENTIALS_FILE);
    assert_eq!(
        store.store(SERVER, &creds("t1")).unwrap(),
        Stored::File(path.clone())
    );
    store
        .store("https://other.example.org", &creds("t2"))
        .unwrap();
    assert_eq!(
        store.load(SERVER).unwrap(),
        (creds("t1"), Stored::File(path.clone()))
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    store.remove("https://other.example.org").unwrap();
    store.remove(SERVER).unwrap();
    assert_eq!(store.load(SERVER), None);
    assert_eq!(read_credentials(&path).unwrap(), BTreeMap::new());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
}

/// R-3.3.61: with a keychain the token goes there, and an older copy in the file goes away, so a
/// locked keychain never brings back a stale token; a keychain that refuses falls back to the
/// file.
#[test]
fn r_3_3_61_the_keychain_comes_first_and_the_file_is_the_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let keychain = Arc::new(MemoryKeychain::default());
    let store = AccountStore::new(
        Some(keychain.clone() as Arc<dyn Keychain>),
        Some(dir.path().to_path_buf()),
    );
    keychain
        .broken
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(matches!(
        store.store(SERVER, &creds("old")).unwrap(),
        Stored::File(_)
    ));
    keychain
        .broken
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        store.store(SERVER, &creds("new")).unwrap(),
        Stored::Keychain
    );
    assert_eq!(
        store.load(SERVER).unwrap(),
        (creds("new"), Stored::Keychain)
    );
    keychain
        .broken
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(store.load(SERVER), None, "the stale file copy is gone");
}

/// R-3.3.61: no keychain and no config folder: nowhere to keep a token, and nothing is written.
#[test]
fn r_3_3_61_no_keychain_and_no_config_folder_keep_nothing() {
    let store = AccountStore::new(None, None);
    assert!(matches!(
        store.store(SERVER, &creds("t")),
        Err(AccountError::NoPlace)
    ));
    assert!(store.servers().unwrap().servers.is_empty());
    assert!(store.forget_sign_in(SERVER).is_ok());
}

/// A store in a temporary folder without a keychain, and its accounts file.
fn accounts_in_temp() -> (tempfile::TempDir, AccountStore, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let store = AccountStore::new(None, Some(dir.path().to_path_buf()));
    let path = store.accounts_file().unwrap();
    (dir, store, path)
}

/// R-3.4.32: `accounts.json` lists the signed-in account and the accepted certificate; signing
/// out forgets the account and keeps the certificate; an empty entry goes away; fields a newer
/// version wrote are kept.
#[test]
fn r_3_4_32_the_accounts_file_lists_servers_and_keeps_what_it_does_not_know() {
    let (dir, store, path) = accounts_in_temp();
    std::fs::write(
        &path,
        r#"{"servers":{"https://sync.example.org":{"later":1}},"version":2}"#,
    )
    .unwrap();
    store
        .update_server(SERVER, |e| {
            e.account = Some(Account {
                email: "me@example.org".to_owned(),
                device_id: "dev1".to_owned(),
                device_name: "laptop".to_owned(),
            });
            e.certificate = Some("ab".repeat(32));
        })
        .unwrap();
    store.store(SERVER, &creds("t")).unwrap();
    store.forget_sign_in(SERVER).unwrap();
    let entry = store.server(SERVER).unwrap();
    assert_eq!(entry.account, None);
    assert_eq!(entry.certificate, Some("ab".repeat(32)));
    assert_eq!(store.load(SERVER), None);
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(raw["version"], 2);
    assert_eq!(raw["servers"][SERVER]["later"], 1);
    // With nothing left the entry goes.
    store
        .update_server("https://gone.example.org", |e| e.certificate = None)
        .unwrap();
    assert!(
        !store
            .servers()
            .unwrap()
            .servers
            .contains_key("https://gone.example.org")
    );
    // No temporary file is left beside it. The folder also holds the lock file (decision
    // 2026-12-21-account-files-change-under-a-lock-file: was 2 files before it).
    let mut names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [ACCOUNTS_FILE, LOCK_FILE, CREDENTIALS_FILE],
        "{names:?}"
    );
}

/// R-3.4.32: an accounts file that is not one is never overwritten (the pins in it are kept for
/// the user to mend), and says which file it is.
#[test]
fn r_3_4_32_an_unreadable_accounts_file_is_left_as_it_is() {
    let (_dir, store, path) = accounts_in_temp();
    std::fs::write(&path, "not json").unwrap();
    let err = store
        .update_server(SERVER, |e| e.certificate = None)
        .unwrap_err();
    assert!(err.to_string().contains(ACCOUNTS_FILE), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not json");
}

/// R-3.3.61: the user's config folder from `XDG_CONFIG_HOME`, then `APPDATA` on Windows, then
/// `HOME`; an empty variable counts as unset. Before the token left the vault, a Windows machine
/// without `HOME` had no user file and the vault's file stood in for it.
#[test]
fn r_3_3_61_the_config_folder_comes_from_the_environment() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| std::ffi::OsString::from(v))
        }
    };
    let dir = |base: &str| Some(Path::new(base).join("allmend"));
    let all: &[(&str, &str)] = &[
        ("XDG_CONFIG_HOME", "/x"),
        ("APPDATA", "/app"),
        ("HOME", "/h"),
    ];
    assert_eq!(config_dir_in(env(all), true), dir("/x"));
    assert_eq!(config_dir_in(env(all), false), dir("/x"));
    let no_xdg: &[(&str, &str)] = &[("XDG_CONFIG_HOME", ""), ("APPDATA", "/app"), ("HOME", "/h")];
    assert_eq!(config_dir_in(env(no_xdg), true), dir("/app"));
    assert_eq!(
        config_dir_in(env(no_xdg), false),
        Some(Path::new("/h").join(".config").join("allmend"))
    );
    let only_appdata: &[(&str, &str)] = &[("APPDATA", "/app")];
    assert_eq!(config_dir_in(env(only_appdata), true), dir("/app"));
    assert_eq!(config_dir_in(env(only_appdata), false), None);
    assert_eq!(config_dir_in(env(&[]), true), None);
}

proptest::proptest! {
    /// R-3.3.61: a server URL is canonical once: trimming and trailing slashes change nothing
    /// after the first time, and only `http(s)://` with something after it is one.
    #[test]
    fn r_3_3_61_server_urls_are_canonical_once(
        scheme in "(https?|ftp|)(://)?",
        rest in "[a-z0-9.:/-]{0,20}",
        pad in "[ /]{0,3}",
    ) {
        let raw = format!("{pad}{scheme}{rest}{pad}");
        match server_url(&raw) {
            Ok(url) => {
                proptest::prop_assert!(url.starts_with("http://") || url.starts_with("https://"));
                proptest::prop_assert!(!url.ends_with('/'));
                proptest::prop_assert_eq!(server_url(&url).ok(), Some(url.clone()));
                proptest::prop_assert_eq!(server_url(&format!("{url}/")).ok(), Some(url));
            }
            Err(e) => proptest::prop_assert!(matches!(e, AccountError::NotAServer(_))),
        }
    }
}

/// R-3.8.6: a device id that the server could not have made never reaches the request path, so
/// `../vaults/x` is no way to another endpoint; nothing is sent (the server here is unreachable).
#[cfg(feature = "http")]
#[test]
fn r_3_8_6_a_device_id_never_leaves_its_path_segment() {
    let api = AccountApi::new("http://127.0.0.1:9", AccountApi::default_client().unwrap());
    for id in ["", "../vaults/x", "a/b", "a?b", "a b", "%2e%2e"] {
        let refused = api.revoke_device("t", id).unwrap_err();
        assert!(
            matches!(&refused, ApiFailure::Refused { status: 404, .. }),
            "{id}: {refused}"
        );
    }
    assert!(matches!(
        api.revoke_device("t", "dev_01-AB").unwrap_err(),
        ApiFailure::Offline(_)
    ));
}

/// A store over `keychain` in a fresh temporary folder.
fn with_keychain(keychain: &Arc<MemoryKeychain>) -> (tempfile::TempDir, AccountStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = AccountStore::new(
        Some(keychain.clone() as Arc<dyn Keychain>),
        Some(dir.path().to_path_buf()),
    );
    (dir, store)
}

fn set_broken(keychain: &MemoryKeychain, broken: bool) {
    keychain
        .broken
        .store(broken, std::sync::atomic::Ordering::SeqCst);
}

fn creds_of(token: &str, device_id: &str) -> Credentials {
    Credentials {
        device_id: device_id.to_owned(),
        ..creds(token)
    }
}

fn list(store: &AccountStore, device_id: &str) {
    store
        .update_server(SERVER, |e| {
            e.account = Some(Account {
                email: "me@example.org".to_owned(),
                device_id: device_id.to_owned(),
                device_name: "laptop".to_owned(),
            });
        })
        .unwrap();
}

/// R-3.4.32: a keychain that does not answer at sign-out keeps the sign-in (here, in
/// `accounts.json` and on the server: nothing is told), rather than reporting it gone while the
/// token comes back once the keychain answers; it is signed out once it does.
#[test]
fn r_3_4_32_a_locked_keychain_keeps_the_sign_in_at_sign_out() {
    let keychain = Arc::new(MemoryKeychain::default());
    let (_dir, store) = with_keychain(&keychain);
    assert_eq!(store.store(SERVER, &creds("t")).unwrap(), Stored::Keychain);
    list(&store, "dev1");
    set_broken(&keychain, true);
    let mut told = false;
    let err = store
        .sign_out(SERVER, |_| {
            told = true;
            true
        })
        .unwrap_err();
    assert!(matches!(err, AccountError::KeychainUnavailable(_)), "{err}");
    assert!(!told, "nothing is sent without the token");
    assert!(store.server(SERVER).unwrap().account.is_some());
    // The 401 path's forgetting reports it as well.
    assert!(matches!(
        store.forget_sign_in(SERVER),
        Err(AccountError::KeychainUnavailable(_))
    ));
    assert!(store.server(SERVER).unwrap().account.is_some());
    set_broken(&keychain, false);
    let mut sent = None;
    let told = store
        .sign_out(SERVER, |token| {
            sent = Some(token.to_owned());
            true
        })
        .unwrap();
    assert!(told);
    assert_eq!(sent.as_deref(), Some("t"));
    assert_eq!(store.load(SERVER), None);
    assert_eq!(store.server(SERVER).unwrap().account, None);
}

/// R-3.4.32: signing out with no token held: nothing to tell when no sign-in is listed; a listed
/// one whose token is gone is forgotten, and the server was not told.
#[test]
fn r_3_4_32_signing_out_without_a_token() {
    let (_dir, store, _path) = accounts_in_temp();
    assert!(store.sign_out(SERVER, |_| unreachable!()).unwrap());
    list(&store, "dev1");
    assert!(!store.sign_out(SERVER, |_| unreachable!()).unwrap());
    assert_eq!(store.server(SERVER).unwrap().account, None);
}

/// A keychain that answers reads but refuses every change.
struct ReadOnly(MemoryKeychain);

impl Keychain for ReadOnly {
    fn get(&self, server: &str) -> Option<String> {
        self.0.get(server)
    }
    fn set(&self, _: &str, _: &str) -> bool {
        false
    }
    fn delete(&self, _: &str) -> bool {
        false
    }
}

/// R-3.3.61: a sign-in kept in the file because the keychain refused it never loses to the
/// keychain's earlier entry once the keychain answers again (that token was revoked).
#[test]
fn r_3_3_61_a_sign_in_kept_in_the_file_wins_over_an_older_keychain_entry() {
    // The keychain refuses writes but answers reads: the old entry is removed if it lets it.
    let keychain = Arc::new(MemoryKeychain::default());
    let (_dir, store) = with_keychain(&keychain);
    store.store(SERVER, &creds_of("old", "dev-old")).unwrap();
    list(&store, "dev-old");
    set_broken(&keychain, true);
    assert!(matches!(
        store.store(SERVER, &creds_of("new", "dev-new")).unwrap(),
        Stored::File(_)
    ));
    list(&store, "dev-new");
    set_broken(&keychain, false);
    assert_eq!(store.load(SERVER).unwrap().0.token, "new");

    // A keychain that refused the removal too: the device `accounts.json` lists decides.
    let inner = MemoryKeychain::default();
    assert!(inner.set(
        SERVER,
        &serde_json::to_string(&creds_of("old", "dev-old")).unwrap()
    ));
    let dir = tempfile::tempdir().unwrap();
    let store = AccountStore::new(
        Some(Arc::new(ReadOnly(inner)) as Arc<dyn Keychain>),
        Some(dir.path().to_path_buf()),
    );
    assert_eq!(store.load(SERVER).unwrap().0.token, "old");
    store.store(SERVER, &creds_of("new", "dev-new")).unwrap();
    list(&store, "dev-new");
    let (loaded, place) = store.load(SERVER).unwrap();
    assert_eq!(loaded.token, "new");
    assert!(matches!(place, Stored::File(_)));
    // Signing out forgets the file's sign-in; the keychain's unreachable entry is not the
    // one listed.
    assert!(store.forget_sign_in(SERVER).is_ok());
}

/// R-3.3.61: a credentials file that cannot be read is left as it is (the other servers' tokens
/// in it cannot be rebuilt), and says which file it is.
#[test]
fn r_3_3_61_an_unreadable_credentials_file_is_never_overwritten() {
    let (_dir, store, _path) = accounts_in_temp();
    let path = store.credentials_file().unwrap();
    std::fs::write(&path, "{\"https://other.example.org\": {\"tok").unwrap();
    let err = store.store(SERVER, &creds("t")).unwrap_err();
    assert!(err.to_string().contains(CREDENTIALS_FILE), "{err}");
    assert!(store.remove(SERVER).is_err());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\"https://other.example.org\": {\"tok"
    );
    assert_eq!(store.load(SERVER), None);
    // An empty file holds nothing to lose.
    std::fs::write(&path, "").unwrap();
    store.store(SERVER, &creds("t")).unwrap();
    assert_eq!(store.load(SERVER).unwrap().0, creds("t"));
}

/// R-3.4.32: changes to `accounts.json` and the credentials file from many threads at once (the
/// app runs each command on its own) all land, and the files stay readable.
#[test]
fn r_3_4_32_concurrent_changes_to_the_account_files_all_land() {
    let (_dir, store, _path) = accounts_in_temp();
    let servers: Vec<String> = (0..16)
        .map(|i| format!("https://s{i}.example.org"))
        .collect();
    std::thread::scope(|scope| {
        for (i, server) in servers.iter().enumerate() {
            let store = store.clone();
            scope.spawn(move || {
                for round in 0..5 {
                    store
                        .update_server(server, |e| {
                            e.certificate = Some(format!("{i:02}{round}").repeat(20));
                        })
                        .unwrap();
                    store.store(server, &creds(&format!("t{i}"))).unwrap();
                }
            });
        }
    });
    let file = store.servers().unwrap();
    assert_eq!(file.servers.len(), servers.len());
    for (i, server) in servers.iter().enumerate() {
        assert_eq!(
            file.servers[server].certificate,
            Some(format!("{i:02}4").repeat(20))
        );
        assert_eq!(store.load(server).unwrap().0, creds(&format!("t{i}")));
    }
}

/// R-3.3.61: a config folder this user cannot write (a read-only secret mount, a read-only home)
/// still yields the token kept in it: no lock file can be made there, and nothing can change the
/// file either, so it is read without the lock.
#[cfg(unix)]
#[test]
fn r_3_3_61_a_read_only_config_folder_still_yields_its_token() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("allmend");
    let store = AccountStore::new(None, Some(config.clone()));
    store.store(SERVER, &creds("t1")).unwrap();
    std::fs::remove_file(config.join(LOCK_FILE)).unwrap();
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o555)).unwrap();
    let writable = std::fs::File::create(config.join("probe")).is_ok();
    let loaded = store.load(SERVER);
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A user the folder's mode does not bind (root) makes the lock file as before.
    assert!(!writable || config.join(LOCK_FILE).exists());
    assert_eq!(
        loaded,
        Some((creds("t1"), Stored::File(config.join(CREDENTIALS_FILE))))
    );
}
