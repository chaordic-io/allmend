// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync client's state machine against the in-process server, under random interleavings
//! of edits, renames, syncs and network loss on three devices (R-3.4.22 to R-3.4.26): once
//! everyone is back online and has synced, every device has the same files, every line any
//! device wrote is still there, and every client's bases are the server's head.

use std::collections::BTreeMap;
use std::sync::Arc;

use proptest::prelude::*;
use vault_core::history::Actor;
use vault_core::ids::SeededIdGen;
use vault_core::paths::VaultPath;
use vault_core::sync::{MemoryServer, MemoryTransport, SyncClient, SyncOptions, is_synced};
use vault_core::vault::{
    CONFIG_PATH, ContentHash, Fs, ManualClock, MemoryFs, NewContent, Vault, VaultConfig, VaultEnv,
};

#[derive(Debug, Clone)]
enum Action {
    Append {
        device: usize,
        file: usize,
    },
    Rename {
        device: usize,
        from: usize,
        to: usize,
    },
    Sync {
        device: usize,
    },
    Offline {
        device: usize,
        offline: bool,
    },
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        4 => (0..3usize, 0..3usize).prop_map(|(device, file)| Action::Append { device, file }),
        1 => (0..3usize, 0..3usize, 0..3usize)
            .prop_map(|(device, from, to)| Action::Rename { device, from, to }),
        3 => (0..3usize).prop_map(|device| Action::Sync { device }),
        1 => (0..3usize, any::<bool>()).prop_map(|(device, offline)| Action::Offline { device, offline }),
    ]
}

struct Device {
    fs: Arc<MemoryFs>,
    vault: Vault,
    transport: MemoryTransport,
    client: SyncClient,
}

fn path(file: usize) -> VaultPath {
    VaultPath::new(&format!("notes/f{file}.md")).unwrap()
}

fn device(server: &MemoryServer, n: usize) -> Device {
    let fs = Arc::new(MemoryFs::new());
    let env = VaultEnv {
        clock: Arc::new(ManualClock::new("2026-11-25T10:00:00Z".parse().unwrap())),
        id_gen: Box::new(SeededIdGen::new(n as u64 + 1)),
    };
    let config = VaultConfig::new("Shared", "UTC");
    fs.write_atomic(
        &VaultPath::new(CONFIG_PATH).unwrap(),
        config.to_toml().as_bytes(),
    )
    .unwrap();
    let vault = Vault::open(fs.clone(), env).unwrap();
    let name = format!("d{n}");
    let transport = server.connect(
        format!("user:{name}").parse().unwrap(),
        Some(name.parse().unwrap()),
    );
    let client = SyncClient::new(
        vault.clone(),
        Arc::new(transport.clone()),
        SyncOptions::new(name.parse().unwrap(), name.clone()),
    );
    Device {
        fs,
        vault,
        transport,
        client,
    }
}

fn files(d: &Device) -> BTreeMap<String, Vec<u8>> {
    d.fs.list()
        .unwrap()
        .files
        .into_iter()
        .filter(|p| is_synced(p.as_str()))
        .map(|p| {
            let bytes = d.fs.read(&p).unwrap().unwrap();
            (p.to_string(), bytes)
        })
        .collect()
}

fn run(actions: &[Action]) -> Result<(), TestCaseError> {
    let server = MemoryServer::new();
    let devices: Vec<Device> = (0..3).map(|n| device(&server, n)).collect();
    let mut written: Vec<String> = Vec::new();
    for action in actions {
        match *action {
            Action::Append { device, file } => {
                let d = &devices[device];
                let line = format!("- [ ] line {} from d{device}", written.len());
                let current = d.vault.read(&path(file)).unwrap();
                let text = match &current {
                    Some(v) => format!("{}{line}\n", v.content),
                    None => format!("# F{file}\n\n{line}\n"),
                };
                d.vault
                    .write(
                        &path(file),
                        current.as_ref().map(|v| &v.hash),
                        &NewContent::Text(text),
                        &Actor::Cli,
                    )
                    .unwrap();
                written.push(line);
            }
            Action::Rename { device, from, to } => {
                let d = &devices[device];
                if from != to
                    && let Some(v) = d.vault.read(&path(from)).unwrap()
                    && d.vault.read(&path(to)).unwrap().is_none()
                {
                    d.vault
                        .rename(&path(from), &path(to), &v.hash, &Actor::Cli)
                        .unwrap();
                }
            }
            Action::Sync { device } => {
                // Offline rounds fail; every other failure is a bug.
                if let Err(e) = devices[device].client.sync() {
                    prop_assert!(
                        matches!(
                            e,
                            vault_core::sync::SyncError::Transport(
                                vault_core::sync::TransportError::Offline(_)
                            )
                        ),
                        "{e}"
                    );
                }
            }
            Action::Offline { device, offline } => devices[device].transport.set_online(!offline),
        }
    }
    for d in &devices {
        d.transport.set_online(true);
    }
    // Everyone syncs until nothing moves.
    for _ in 0..8 {
        let mut moved = false;
        for d in &devices {
            let report = d.client.sync().unwrap();
            moved |= !report.pushed.is_empty() || !report.updated.is_empty();
        }
        if !moved {
            break;
        }
    }
    let first = files(&devices[0]);
    for d in &devices[1..] {
        prop_assert_eq!(&files(d), &first, "devices diverged");
    }
    let (_, head) = server.snapshot();
    for d in &devices {
        prop_assert_eq!(&d.client.state().unwrap().bases, &head);
        let hashes: Vec<_> = first.values().map(|b| ContentHash::of(b)).collect();
        prop_assert_eq!(hashes.len(), head.len());
    }
    let all: String = first
        .values()
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .collect();
    for line in &written {
        let text = line.trim_start_matches("- [ ] ");
        prop_assert!(all.contains(text), "lost `{}`:\n{}", line, all);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]
    #[test]
    fn r_3_4_26_devices_converge_and_keep_every_line(actions in proptest::collection::vec(action(), 1..40)) {
        // R-3.4.22, R-3.4.23, R-3.4.24, R-3.4.25, R-3.4.26
        run(&actions)?;
    }
}
