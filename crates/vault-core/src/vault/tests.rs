#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use jiff::Timestamp;

use super::*;
use crate::format::Edit;
use crate::history::{ChangeFilter, blob_path, log_path};
use crate::ids::SeededIdGen;
use crate::model::Span;

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn h(s: &str) -> ContentHash {
    ContentHash::of(s.as_bytes())
}

fn env() -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2026-11-25T10:00:00Z".parse::<Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(7)),
    }
}

/// A reopening on 2027-01-10, past history's compaction window of everything [`env`] wrote.
fn later() -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2027-01-10T10:00:00Z".parse::<Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(8)),
    }
}

fn claude() -> Actor {
    Actor::Agent("claude".into())
}

fn new_vault() -> (Arc<MemoryFs>, Vault) {
    let fs = Arc::new(MemoryFs::new());
    let vault = Vault::init(
        fs.clone(),
        VaultConfig::new("Personal", "Europe/London"),
        &Actor::System,
        env(),
    )
    .unwrap();
    (fs, vault)
}

fn text(s: &str) -> NewContent {
    NewContent::Text(s.to_owned())
}

#[test]
fn r_3_3_3_init_creates_the_layout() {
    // R-3.3.3; views/By project.md since
    // docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md;
    // `.allmend/.gitignore` since R-3.3.117 (docs/proposals/bring-your-own-sync.md §3.1).
    let (fs, vault) = new_vault();
    let files: Vec<String> = fs
        .list()
        .unwrap()
        .files
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        files,
        [
            ".allmend/.gitignore",
            ".allmend/config.toml",
            "AGENTS.md",
            "Inbox.md",
            "views/By project.md",
            "views/Today.md",
            "views/Upcoming.md"
        ]
    );
    assert_eq!(
        vault.read(&p("Inbox.md")).unwrap().unwrap().content,
        INBOX_MD
    );
    assert_eq!(
        vault.read(&p("AGENTS.md")).unwrap().unwrap().content,
        AGENTS_MD
    );
    let config = vault.read(&p(CONFIG_PATH)).unwrap().unwrap().content;
    assert!(
        config.contains("name = \"Personal\"") && config.contains("timezone = \"Europe/London\"")
    );
    // Each file is a change by the init actor (seven files since `.allmend/.gitignore`).
    let records = vault.history().records().unwrap();
    assert_eq!(records.len(), 7);
    assert!(
        records
            .iter()
            .all(|r| r.actor == Actor::System && r.op == ChangeOp::Create)
    );
    assert_eq!(vault.config().name, "Personal");
    // Again: refused.
    let again = Vault::init(fs.clone(), VaultConfig::default(), &Actor::System, env());
    assert_eq!(again.unwrap_err(), VaultError::AlreadyInitialised);
    assert!(
        VaultError::AlreadyInitialised
            .to_string()
            .contains("already")
    );
}

#[test]
fn r_3_1_65_init_writes_the_given_statuses_and_they_round_trip() {
    // R-3.1.65 (docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md):
    // a new vault's config holds the names its creator gave, trimmed, in their order.
    let fs = Arc::new(MemoryFs::new());
    let mut config = VaultConfig::new("Arbeit", "UTC");
    config.statuses = Some(vec![
        "In Arbeit".to_owned(),
        " Blockiert ".to_owned(),
        "Wartet".to_owned(),
    ]);
    let vault = Vault::init(fs.clone(), config, &Actor::System, env()).unwrap();
    let text = String::from_utf8(fs.read(&p(CONFIG_PATH)).unwrap().unwrap()).unwrap();
    assert!(
        text.contains("statuses = [\"In Arbeit\", \"Blockiert\", \"Wartet\"]\n"),
        "{text}"
    );
    assert_eq!(
        vault.config().statuses(),
        ["In Arbeit", "Blockiert", "Wartet"]
    );
    // Read back and written again, the config is the same text.
    let parsed = VaultConfig::parse(&text).unwrap();
    assert_eq!(parsed.to_toml(), text);
    let reopened = Vault::open(fs, env()).unwrap();
    assert_eq!(
        reopened.config().statuses(),
        ["In Arbeit", "Blockiert", "Wartet"]
    );
}

#[test]
fn r_3_1_65_init_without_statuses_writes_the_english_defaults() {
    // R-3.1.65: a caller that gives no names (the CLI) gets the English ones, written.
    let (fs, _) = new_vault();
    let text = String::from_utf8(fs.read(&p(CONFIG_PATH)).unwrap().unwrap()).unwrap();
    assert!(
        text.contains("statuses = [\"In progress\", \"Blocked\", \"Waiting\"]\n"),
        "{text}"
    );
}

#[test]
fn r_3_1_65_init_refuses_statuses_a_config_could_not_hold() {
    // R-3.1.65: names the config would reject create nothing.
    for names in [vec!["a)"], vec!["Blocked", "blocked"], vec![" "]] {
        let fs = Arc::new(MemoryFs::new());
        let config = VaultConfig {
            statuses: Some(names.iter().map(|n| (*n).to_owned()).collect()),
            ..VaultConfig::default()
        };
        let err = Vault::init(fs.clone(), config, &Actor::System, env()).unwrap_err();
        assert!(
            matches!(
                err,
                VaultError::Config(ConfigError::Value {
                    key: "statuses",
                    ..
                })
            ),
            "{names:?}: {err:?}"
        );
        assert!(fs.list().unwrap().files.is_empty(), "{names:?}");
    }
}

#[test]
fn r_3_3_3_init_keeps_existing_files_and_uses_the_configured_inbox() {
    // R-3.3.3
    let fs = Arc::new(MemoryFs::new());
    fs.write_atomic(&p("AGENTS.md"), b"my own rules\n").unwrap();
    let mut config = VaultConfig::new("Work", "UTC");
    config.inbox = p("Capture/Inbox.md");
    let vault = Vault::init(fs.clone(), config, &Actor::Cli, env()).unwrap();
    assert_eq!(
        fs.read(&p("AGENTS.md")).unwrap().unwrap(),
        b"my own rules\n"
    );
    assert!(fs.read(&p("Capture/Inbox.md")).unwrap().is_some());
    assert!(fs.read(&p("Inbox.md")).unwrap().is_none());
    // The existing AGENTS.md was seen and recorded as it was found.
    let agents = vault
        .history()
        .list(&ChangeFilter {
            path: Some(p("AGENTS.md")),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].actor, Actor::External);
    assert_eq!(agents[0].after, Some(h("my own rules\n")));
}

#[test]
fn r_3_3_3_default_views_are_valid_queries() {
    // R-3.3.3
    for view in [TODAY_MD, UPCOMING_MD, BY_PROJECT_MD] {
        let body = view
            .split("```query\n")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        crate::query::parse(body).unwrap();
    }
    for needle in [
        "@id",
        "allmend lint",
        "Inbox.md",
        "@every",
        "@prev",
        ".allmend/local",
        // R-3.1.59 (proposal attachments step 6).
        "![[attachments/",
    ] {
        assert!(AGENTS_MD.contains(needle), "{needle}");
    }
}

#[test]
fn r_3_3_4_open_reads_config_and_keeps_unknown_keys() {
    // R-3.3.4
    let fs = Arc::new(MemoryFs::new());
    assert_eq!(
        Vault::open(fs.clone(), env()).unwrap_err(),
        VaultError::NotInitialised
    );
    fs.write_atomic(&p(CONFIG_PATH), b"name = \"X\"\nlater = { a = 1 }\n")
        .unwrap();
    let vault = Vault::open(fs.clone(), env()).unwrap();
    assert_eq!(vault.config().name, "X");
    assert!(vault.config().extra.contains_key("later"));
    assert!(format!("{vault:?}").contains("Vault"));
    fs.write_atomic(&p(CONFIG_PATH), b"week_start = 1\n")
        .unwrap();
    assert!(matches!(
        Vault::open(fs.clone(), env()),
        Err(VaultError::Config(_))
    ));
    fs.write_atomic(&p(CONFIG_PATH), &[0xff, 0xfe]).unwrap();
    assert!(matches!(
        Vault::open(fs, env()),
        Err(VaultError::NotUtf8(_))
    ));
}

#[test]
fn r_3_3_5_cas_write_create_modify_delete() {
    // R-3.3.5
    let (_, vault) = new_vault();
    let note = p("notes/a.md");
    let created = vault.write(&note, None, &text("one\n"), &claude()).unwrap();
    let c = created.change().unwrap().clone();
    assert_eq!(
        (c.op, c.before, c.after),
        (ChangeOp::Create, None, Some(h("one\n")))
    );
    assert_eq!(c.actor, claude());
    // Creating again: conflict with the current content.
    match vault.write(&note, None, &text("x"), &claude()).unwrap() {
        WriteOutcome::Conflict {
            current_hash,
            current_content,
        } => {
            assert_eq!(current_hash, Some(h("one\n")));
            assert_eq!(current_content.as_deref(), Some("one\n"));
        }
        other => panic!("{other:?}"),
    }
    // A stale hash: conflict, nothing written.
    let stale = vault
        .write(&note, Some(&h("zzz")), &text("two\n"), &claude())
        .unwrap();
    assert!(matches!(stale, WriteOutcome::Conflict { .. }));
    assert!(stale.change().is_none());
    assert_eq!(vault.read(&note).unwrap().unwrap().content, "one\n");
    // Edits apply to the expected version.
    let edits = NewContent::Edits(vec![Edit::replace(Span::new(0, 3), "two")]);
    let modified = vault
        .write(&note, Some(&h("one\n")), &edits, &Actor::Cli)
        .unwrap();
    assert_eq!(modified.change().unwrap().op, ChangeOp::Modify);
    let version = vault.read(&note).unwrap().unwrap();
    assert_eq!(version.content, "two\n");
    assert_eq!(version.hash, h("two\n"));
    // Same content: unchanged, not recorded.
    let before = vault.history().records().unwrap().len();
    let same = vault
        .write(&note, Some(&h("two\n")), &text("two\n"), &Actor::Cli)
        .unwrap();
    assert_eq!(
        same,
        WriteOutcome::Unchanged {
            hash: Some(h("two\n"))
        }
    );
    assert_eq!(vault.history().records().unwrap().len(), before);
    // Delete expects the hash.
    let deleted = vault
        .write(&note, Some(&h("two\n")), &NewContent::Delete, &Actor::Cli)
        .unwrap();
    assert_eq!(deleted.change().unwrap().op, ChangeOp::Delete);
    assert!(vault.read(&note).unwrap().is_none());
    // Deleting a missing file that is expected missing: unchanged.
    assert_eq!(
        vault
            .write(&note, None, &NewContent::Delete, &Actor::Cli)
            .unwrap(),
        WriteOutcome::Unchanged { hash: None }
    );
}

#[test]
fn r_3_3_5_write_errors() {
    // R-3.3.5
    let (fs, vault) = new_vault();
    let local = p(".allmend/local/x.md");
    assert_eq!(
        vault
            .write(&local, None, &text("x"), &Actor::Cli)
            .unwrap_err(),
        VaultError::LocalPath(local.clone())
    );
    assert!(matches!(
        vault.write_with_retry(&local, &Actor::Cli, 3, |_| Ok::<_, ()>(None)),
        Err(RetryError::Vault(VaultError::LocalPath(_)))
    ));
    let missing = p("missing.md");
    let edits = NewContent::Edits(vec![Edit::insert(0, "x")]);
    assert_eq!(
        vault
            .write(&missing, None, &edits, &Actor::Cli)
            .unwrap_err(),
        VaultError::EditMissing(missing)
    );
    let bad_edit = NewContent::Edits(vec![Edit::insert(999, "x")]);
    let inbox = vault.read(&p("Inbox.md")).unwrap().unwrap();
    assert!(matches!(
        vault.write(&p("Inbox.md"), Some(&inbox.hash), &bad_edit, &Actor::Cli),
        Err(VaultError::Edit(_))
    ));
    fs.write_atomic(&p("bin.md"), &[0xff]).unwrap();
    assert!(matches!(
        vault.read(&p("bin.md")),
        Err(VaultError::NotUtf8(_))
    ));
    let conflict = vault
        .write(&p("bin.md"), None, &text("x"), &Actor::Cli)
        .unwrap();
    match conflict {
        WriteOutcome::Conflict {
            current_content, ..
        } => assert_eq!(current_content.as_deref(), Some("\u{fffd}")),
        other => panic!("{other:?}"),
    }
    for e in [
        VaultError::NotInitialised,
        VaultError::NotUtf8(p("a.md")),
        VaultError::EditMissing(p("a.md")),
        VaultError::UnknownChange(crate::history::ChangeId::new(Timestamp::UNIX_EPOCH, 1)),
        VaultError::MissingBlob(h("x")),
        VaultError::LocalPath(p("a.md")),
        VaultError::Random("none".into()),
    ] {
        assert_ne!(e.to_string(), "");
    }
}

#[test]
fn r_3_3_6_write_with_retry_reapplies_the_op() {
    // R-3.3.6
    let (_, vault) = new_vault();
    let inbox = p("Inbox.md");
    let add = |line: &'static str| {
        move |current: Option<&str>| {
            Ok::<_, String>(Some(format!("{}{line}\n", current.unwrap_or_default())))
        }
    };
    let out = vault
        .write_with_retry(&inbox, &claude(), DEFAULT_RETRIES, add("- [ ] a"))
        .unwrap();
    assert_eq!(out.change().unwrap().op, ChangeOp::Modify);
    let created = vault
        .write_with_retry(&p("new.md"), &claude(), 0, add("x"))
        .unwrap();
    assert_eq!(created.change().unwrap().op, ChangeOp::Create);
    assert_eq!(
        vault.read(&inbox).unwrap().unwrap().content,
        "# Inbox\n- [ ] a\n"
    );
    let failed = vault.write_with_retry(&inbox, &claude(), 3, |_| {
        Err::<Option<String>, _>("nope".to_owned())
    });
    assert_eq!(failed.unwrap_err(), RetryError::Op("nope".to_owned()));
    let removed = vault
        .write_with_retry(&p("new.md"), &claude(), 3, |_| Ok::<_, ()>(None))
        .unwrap();
    assert_eq!(removed.change().unwrap().op, ChangeOp::Delete);
    let err: RetryError<String> = RetryError::Conflict {
        path: inbox,
        attempts: 4,
        current_hash: None,
        current_content: None,
    };
    assert!(err.to_string().contains("4 attempts"));
}

#[test]
fn r_3_3_7_conflicts_record_every_version_seen() {
    // R-3.3.6, R-3.3.7
    // Every swap reports that someone else changed the file first.
    let fs = Arc::new(super::TestFs {
        contended: true,
        ..super::TestFs::default()
    });
    let vault = Vault::init(fs.clone(), VaultConfig::default(), &Actor::System, env()).unwrap();
    let path = p("busy.md");
    let err = vault
        .write_with_retry(&path, &claude(), 2, |c| {
            Ok::<_, ()>(Some(format!("{}+", c.unwrap_or_default())))
        })
        .unwrap_err();
    match err {
        RetryError::Conflict {
            attempts,
            current_content,
            ..
        } => {
            assert_eq!(attempts, 3);
            assert!(current_content.unwrap().starts_with("theirs-"));
        }
        other => panic!("{other:?}"),
    }
    let records = vault
        .history()
        .list(&ChangeFilter {
            path: Some(path),
            ..Default::default()
        })
        .unwrap();
    // Each attempt: the displaced version and the current one, both by `external`.
    assert_eq!(records.len(), 6);
    assert!(records.iter().all(|r| r.actor == Actor::External));
    for r in &records {
        assert!(vault.history().blob(&r.after.unwrap()).unwrap().is_some());
    }
}

#[test]
fn r_3_3_5_rename() {
    // R-3.3.5
    let (_, vault) = new_vault();
    let inbox = vault.read(&p("Inbox.md")).unwrap().unwrap();
    // Target exists: conflict.
    let out = vault
        .rename(&p("Inbox.md"), &p("AGENTS.md"), &inbox.hash, &Actor::Cli)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Conflict { .. }));
    // Stale hash: conflict.
    let out = vault
        .rename(&p("Inbox.md"), &p("In.md"), &h("x"), &Actor::Cli)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Conflict { .. }));
    let out = vault
        .rename(
            &p("Inbox.md"),
            &p("archive/In.md"),
            &inbox.hash,
            &Actor::Cli,
        )
        .unwrap();
    let change = out.change().unwrap();
    assert_eq!(change.op, ChangeOp::Rename);
    assert_eq!(change.from, Some(p("Inbox.md")));
    assert_eq!(change.before, change.after);
    assert!(vault.read(&p("Inbox.md")).unwrap().is_none());
    assert_eq!(
        vault.read(&p("archive/In.md")).unwrap().unwrap().content,
        INBOX_MD
    );
    assert_eq!(
        vault
            .rename(&p(".allmend/local/a"), &p("b.md"), &inbox.hash, &Actor::Cli)
            .unwrap_err(),
        VaultError::LocalPath(p(".allmend/local/a"))
    );
}

/// A `TestFs` vault with `notes/plan.md` written, for the case-only rename tests.
fn case_vault() -> (Arc<super::TestFs>, Vault, VaultPath) {
    let fs = Arc::new(super::TestFs::default());
    let vault = Vault::init(fs.clone(), VaultConfig::default(), &Actor::System, env()).unwrap();
    let plan = p("notes/plan.md");
    vault
        .write(&plan, None, &text("# Plan\n"), &claude())
        .unwrap();
    (fs, vault, plan)
}

fn renames(vault: &Vault) -> usize {
    let all = vault.history().list(&ChangeFilter::default()).unwrap();
    all.iter().filter(|r| r.op == ChangeOp::Rename).count()
}

#[test]
fn r_3_3_5_a_case_only_rename_that_fails_puts_the_file_back_and_records_nothing() {
    // R-3.3.5, E13: when the second step fails and the move back works, or the first step
    // fails, the file stays where it was, no record is left and history has no rename.
    let (fs, vault, plan) = case_vault();
    let temp = p(&format!("notes/{TEMP_MARKER}rename-plan.md"));
    for failing in [temp, plan.clone()] {
        *fs.fail_rename.lock().unwrap() = Some(failing.clone());
        let hash = vault.read(&plan).unwrap().unwrap().hash;
        let err = vault.rename(&plan, &p("notes/Plan.md"), &hash, &claude());
        assert!(err.is_err(), "{failing}: {err:?}");
        assert_eq!(vault.read(&plan).unwrap().unwrap().content, "# Plan\n");
        assert!(vault.read(&p("notes/Plan.md")).unwrap().is_none());
        assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
        assert_eq!(renames(&vault), 0);
    }
}

#[test]
fn r_3_3_5_a_later_case_only_rename_first_puts_back_one_stopped_half_way() {
    // R-3.3.5, E13: a case-only rename stopped half way on a vault that stays open is put back
    // by the next case-only rename, which never overwrites or drops its record; if putting it
    // back fails, the new rename is refused and the record stays for the next open.
    let (fs, vault, plan) = case_vault();
    let todo = p("notes/todo.md");
    vault
        .write(&todo, None, &text("# Todo\n"), &claude())
        .unwrap();
    let stop = |from: &VaultPath, to: &str| {
        let hash = vault.read(from).unwrap().unwrap().hash;
        fs.fail_temp_renames
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let out = vault.rename(from, &p(to), &hash, &claude());
        fs.fail_temp_renames
            .store(false, std::sync::atomic::Ordering::SeqCst);
        out
    };
    stop(&plan, "notes/Plan.md").unwrap_err();
    assert!(vault.read(&plan).unwrap().is_none());
    // The put-back fails too: the new rename is refused and the record still names plan.
    stop(&todo, "notes/Todo.md").unwrap_err();
    assert_eq!(vault.read(&todo).unwrap().unwrap().content, "# Todo\n");
    // Now it works: plan is back, and todo is renamed.
    let hash = vault.read(&todo).unwrap().unwrap().hash;
    vault
        .rename(&todo, &p("notes/Todo.md"), &hash, &claude())
        .unwrap();
    assert_eq!(vault.read(&plan).unwrap().unwrap().content, "# Plan\n");
    assert_eq!(
        vault.read(&p("notes/Todo.md")).unwrap().unwrap().content,
        "# Todo\n"
    );
    assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
    // A same-named file in the same folder: its temporary name would be the stuck one's.
    stop(&plan, "notes/Plan.md").unwrap_err();
    vault
        .write(&plan, None, &text("# New plan\n"), &claude())
        .unwrap();
    let hash = vault.read(&plan).unwrap().unwrap().hash;
    vault
        .rename(&plan, &p("notes/PLAN.md"), &hash, &claude())
        .unwrap();
    assert_eq!(
        vault.read(&p("notes/PLAN.md")).unwrap().unwrap().content,
        "# New plan\n"
    );
    let beside = vault.read(&p("notes/plan 2.md")).unwrap().unwrap();
    assert_eq!(beside.content, "# Plan\n");
    assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
}

#[test]
fn r_3_3_5_a_case_only_rename_onto_a_letter_case_twin_is_a_conflict_on_the_twin() {
    // R-3.1.3, R-3.3.5: on case-sensitive storage `notes/Plan.md` may be another file; the
    // rename fails as a conflict carrying that target, whether its bytes differ or not, and
    // leaves both files where they are.
    for twin in ["# Their plan\n", "# Plan\n"] {
        let (fs, vault, plan) = case_vault();
        let upper = p("notes/Plan.md");
        vault.write(&upper, None, &text(twin), &claude()).unwrap();
        let hash = vault.read(&plan).unwrap().unwrap().hash;
        let out = vault.rename(&plan, &upper, &hash, &claude()).unwrap();
        match out {
            WriteOutcome::Conflict {
                current_hash,
                current_content,
            } => {
                assert_eq!(current_content.as_deref(), Some(twin));
                assert_eq!(current_hash, Some(ContentHash::of(twin.as_bytes())));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(vault.read(&plan).unwrap().unwrap().content, "# Plan\n");
        assert_eq!(vault.read(&upper).unwrap().unwrap().content, twin);
        assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
        assert_eq!(renames(&vault), 0);
    }
}

#[test]
fn r_3_3_5_a_case_only_rename_stopped_half_way_is_put_back_at_open() {
    // R-3.3.5: a case-only rename goes through a temporary name, which no listing shows; one
    // stopped there (here both later renames fail, as when the disk goes away; a crash leaves
    // the same state) is put back where history has the note when the vault is next opened.
    let fs = Arc::new(super::TestFs::default());
    let vault = Vault::init(fs.clone(), VaultConfig::default(), &Actor::System, env()).unwrap();
    let plan = p("notes/plan.md");
    let interrupt = |vault: &Vault| {
        interrupt_case_rename(&fs, vault, &plan);
        let listed = fs.list().unwrap().files;
        assert!(
            !listed.iter().any(|f| f.as_str().starts_with("notes/")),
            "{listed:?}"
        );
    };
    vault
        .write(&plan, None, &text("# Plan\n"), &claude())
        .unwrap();
    interrupt(&vault);
    let vault = Vault::open(fs.clone(), env()).unwrap();
    assert_eq!(vault.read(&plan).unwrap().unwrap().content, "# Plan\n");
    assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
    let latest = vault.history().list(&ChangeFilter::default()).unwrap();
    assert_eq!(latest.last().unwrap().path, plan);
    // A file that took the old name meanwhile is kept; the note goes beside it.
    interrupt(&vault);
    fs.write_atomic(&plan, b"# Someone else's\n").unwrap();
    let vault = Vault::open(fs.clone(), env()).unwrap();
    assert_eq!(
        vault.read(&plan).unwrap().unwrap().content,
        "# Someone else's\n"
    );
    let beside = vault.read(&p("notes/plan 2.md")).unwrap().unwrap();
    assert_eq!(beside.content, "# Plan\n");
    // Once put back, nothing is left to do: the next open changes nothing.
    let listed = fs.list().unwrap().files;
    Vault::open(fs.clone(), env()).unwrap();
    assert_eq!(fs.list().unwrap().files, listed);
    // A rename that completes leaves no record behind.
    let hash = vault.read(&plan).unwrap().unwrap().hash;
    vault
        .rename(&plan, &p("notes/Plan.md"), &hash, &claude())
        .unwrap();
    assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
    assert!(vault.read(&p("notes/Plan.md")).unwrap().is_some());
}

#[test]
fn r_3_3_5_a_record_of_one_file_from_an_earlier_version_is_still_put_back() {
    // R-3.3.5: the record now lists every file under a temporary name (a folder's); one left by
    // an earlier version names a single file, and is read too.
    let (fs, vault, plan) = case_vault();
    let temp = p(&format!("notes/{TEMP_MARKER}rename-plan.md"));
    drop(vault);
    fs.inner.rename(&plan, &temp).unwrap();
    let record = format!(r#"{{"from":"notes/plan.md","temp":"{temp}"}}"#);
    fs.write_atomic(&p(CASE_RENAME_RECORD), record.as_bytes())
        .unwrap();
    let vault = Vault::open(fs.clone(), env()).unwrap();
    assert_eq!(vault.read(&plan).unwrap().unwrap().content, "# Plan\n");
    assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
}

#[test]
fn r_3_3_5_a_failed_case_rename_recovery_never_stops_the_vault_opening() {
    // Regression (review question, "yes on all", product owner, 2026-11-27): a recovery that
    // failed (here read-only storage, as a backup or snapshot mounted read-only) made
    // `Vault::open` fail, so nothing in the vault could be read. It opens anyway: the note
    // stays under its temporary name, the record stays for the next open, and the error is kept
    // for the caller to report, as a failed compaction's is (R-3.3.5, R-3.3.12, E9).
    let (fs, vault, plan) = case_vault();
    interrupt_case_rename(&fs, &vault, &plan);
    let record = fs.read(&p(CASE_RENAME_RECORD)).unwrap();
    assert!(record.is_some());
    fs.read_only
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let vault = Vault::open(fs.clone(), env()).unwrap();
    assert!(
        matches!(vault.case_rename_error(), Some(VaultError::Fs(_))),
        "{:?}",
        vault.case_rename_error()
    );
    // The warning every shell logs for it (E9), after the compaction's: read-only storage
    // fails that too.
    let warning = format!(
        "case-only rename recovery failed; files keep temporary names until the next open: {}",
        vault.case_rename_error().unwrap()
    );
    assert_eq!(vault.open_warnings().last(), Some(&warning));
    assert!(vault.read(&p("Inbox.md")).unwrap().is_some());
    assert!(vault.read(&plan).unwrap().is_none());
    assert_eq!(fs.read(&p(CASE_RENAME_RECORD)).unwrap(), record);
    // Once the storage is writable, the next open puts the note back and reports nothing.
    fs.read_only
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let vault = Vault::open(fs.clone(), env()).unwrap();
    assert!(vault.case_rename_error().is_none());
    assert_eq!(vault.open_warnings(), Vec::<String>::new());
    assert_eq!(vault.read(&plan).unwrap().unwrap().content, "# Plan\n");
    assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
}

#[test]
fn r_3_3_11_undo_restores_when_unchanged() {
    // R-3.3.11
    let (_, vault) = new_vault();
    let inbox = p("Inbox.md");
    let edit = vault
        .write(
            &inbox,
            Some(&h(INBOX_MD)),
            &text("# Inbox\n- [ ] x\n"),
            &claude(),
        )
        .unwrap();
    let id = edit.change().unwrap().id.clone();
    let user = Actor::User("u1".into());
    match vault.undo(&id, &user).unwrap() {
        UndoOutcome::Undone(record) => {
            assert_eq!(record.actor, user);
            assert_eq!(record.undoes, Some(id.clone()));
            assert_eq!(record.after, Some(h(INBOX_MD)));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(vault.read(&inbox).unwrap().unwrap().content, INBOX_MD);
    // Undoing it again: the file has moved on (it no longer has the after-version).
    match vault.undo(&id, &user).unwrap() {
        UndoOutcome::MovedOn {
            change,
            current_hash,
            diff,
        } => {
            assert_eq!(change.id, id);
            assert_eq!(current_hash, Some(h(INBOX_MD)));
            assert!(diff.contains("-- [ ] x"), "{diff}");
        }
        other => panic!("{other:?}"),
    }
    // Undo a create: the file is removed; undo a delete: it comes back.
    let created = vault
        .write(&p("n.md"), None, &text("n"), &claude())
        .unwrap();
    assert!(matches!(
        vault.undo(&created.change().unwrap().id, &user).unwrap(),
        UndoOutcome::Undone(_)
    ));
    assert!(vault.read(&p("n.md")).unwrap().is_none());
    let deleted = vault
        .write(
            &p("AGENTS.md"),
            Some(&h(AGENTS_MD)),
            &NewContent::Delete,
            &claude(),
        )
        .unwrap();
    assert!(matches!(
        vault.undo(&deleted.change().unwrap().id, &user).unwrap(),
        UndoOutcome::Undone(_)
    ));
    assert_eq!(
        vault.read(&p("AGENTS.md")).unwrap().unwrap().content,
        AGENTS_MD
    );
    // Unknown id.
    let unknown = crate::history::ChangeId::new(Timestamp::UNIX_EPOCH, 5);
    assert_eq!(
        vault.undo(&unknown, &user).unwrap_err(),
        VaultError::UnknownChange(unknown)
    );
}

#[test]
fn r_3_3_11_undo_merges_through_the_hook() {
    // R-3.3.11
    let (_, vault) = new_vault();
    let path = p("m.md");
    vault
        .write(&path, None, &text("a\nb\nc\n"), &Actor::Cli)
        .unwrap();
    let edit = vault
        .write(&path, Some(&h("a\nb\nc\n")), &text("a\nB\nc\n"), &claude())
        .unwrap();
    vault
        .write(
            &path,
            Some(&h("a\nB\nc\n")),
            &text("a\nB\nc\nd\n"),
            &Actor::Cli,
        )
        .unwrap();
    let id = edit.change().unwrap().id.clone();
    let seen = std::sync::Mutex::new(None);
    let merge = |m: UndoMerge<'_>| {
        *seen.lock().unwrap() =
            Some((m.base.to_owned(), m.target.to_owned(), m.current.to_owned()));
        Some("a\nb\nc\nd\n".to_owned())
    };
    match vault.undo_with(&id, &Actor::Cli, &merge).unwrap() {
        UndoOutcome::Merged(record) => assert_eq!(record.undoes, Some(id)),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        seen.lock().unwrap().clone().unwrap(),
        (
            "a\nB\nc\n".into(),
            "a\nb\nc\n".into(),
            "a\nB\nc\nd\n".into()
        )
    );
    assert_eq!(vault.read(&path).unwrap().unwrap().content, "a\nb\nc\nd\n");
}

#[test]
fn r_3_3_7_a_rename_first_records_an_unrecorded_outside_edit() {
    // R-3.3.7: regression, a rename used to skip the outside edit, so its blob was never
    // stored and the rename's `before` did not continue the file's chain.
    let (fs, vault) = new_vault();
    let a = p("a.md");
    let first = vault.write(&a, None, &text("one\n"), &claude()).unwrap();
    let first = first.change().unwrap().clone();
    fs.write_atomic(&a, b"two\n").unwrap();
    let moved = vault
        .rename(&a, &p("b.md"), &h("two\n"), &Actor::Cli)
        .unwrap();
    let moved = moved.change().unwrap().clone();
    let records = vault.history().records().unwrap();
    let at = records.iter().position(|r| r.id == moved.id).unwrap();
    let external = &records[at - 1];
    assert_eq!(
        (&external.path, external.op, &external.actor),
        (&a, ChangeOp::Modify, &Actor::External)
    );
    assert_eq!(external.before, first.after);
    assert_eq!(external.after, Some(h("two\n")));
    assert_eq!(moved.before, external.after);
    assert_eq!(
        vault.history().blob(&h("two\n")).unwrap().as_deref(),
        Some(&b"two\n"[..])
    );
    // The renamed file changes again: undoing the rename has moved on, it does not miss
    // a blob.
    vault
        .write(&p("b.md"), Some(&h("two\n")), &text("three\n"), &claude())
        .unwrap();
    assert!(matches!(
        vault.undo(&moved.id, &Actor::Cli).unwrap(),
        UndoOutcome::MovedOn { .. }
    ));
}

#[test]
fn r_3_3_11_undo_rename_and_missing_blob() {
    // R-3.3.11
    let (fs, vault) = new_vault();
    let inbox = vault.read(&p("Inbox.md")).unwrap().unwrap();
    let moved = vault
        .rename(&p("Inbox.md"), &p("Old.md"), &inbox.hash, &claude())
        .unwrap();
    let id = moved.change().unwrap().id.clone();
    assert!(matches!(
        vault.undo(&id, &Actor::Cli).unwrap(),
        UndoOutcome::Undone(_)
    ));
    assert!(vault.read(&p("Inbox.md")).unwrap().is_some());
    // Renamed back already: moved on.
    assert!(matches!(
        vault.undo(&id, &Actor::Cli).unwrap(),
        UndoOutcome::MovedOn { .. }
    ));
    // A blob removed by hand.
    let edit = vault
        .write(
            &p("Inbox.md"),
            Some(&inbox.hash),
            &text("changed\n"),
            &claude(),
        )
        .unwrap();
    fs.remove(&blob_path(&inbox.hash)).unwrap();
    assert_eq!(
        vault
            .undo(&edit.change().unwrap().id, &Actor::Cli)
            .unwrap_err(),
        VaultError::MissingBlob(inbox.hash)
    );
}

#[test]
fn r_3_3_13_record_external_and_reconcile() {
    // R-3.3.13
    let (fs, vault) = new_vault();
    let inbox = p("Inbox.md");
    // Own writes are not external.
    vault
        .write(&inbox, Some(&h(INBOX_MD)), &text("mine\n"), &claude())
        .unwrap();
    assert_eq!(
        vault.record_external(&inbox, &Actor::External).unwrap(),
        None
    );
    // Another program edits, creates and removes files.
    fs.write_atomic(&inbox, b"theirs\n").unwrap();
    fs.write_atomic(&p("new.md"), b"new\n").unwrap();
    fs.write_atomic(&p(".git/HEAD"), b"ref\n").unwrap();
    fs.remove(&p("AGENTS.md")).unwrap();
    let changes = vault.reconcile(&Actor::External).unwrap();
    let summary: Vec<(String, ChangeOp)> =
        changes.iter().map(|c| (c.path.to_string(), c.op)).collect();
    assert_eq!(
        summary,
        [
            ("AGENTS.md".into(), ChangeOp::Delete),
            ("Inbox.md".into(), ChangeOp::Modify),
            ("new.md".into(), ChangeOp::Create)
        ]
    );
    assert!(changes.iter().all(|c| c.actor == Actor::External));
    assert_eq!(changes[1].before, Some(h("mine\n")));
    // Nothing new: nothing recorded.
    assert_eq!(vault.reconcile(&Actor::External).unwrap(), Vec::new());
    let watcher_actor = Actor::Agent("sandbox".into());
    fs.write_atomic(&inbox, b"agent\n").unwrap();
    assert_eq!(
        vault
            .record_external(&inbox, &watcher_actor)
            .unwrap()
            .unwrap()
            .actor,
        watcher_actor
    );
    assert_eq!(
        vault
            .record_external(&p(".allmend/local/x"), &watcher_actor)
            .unwrap(),
        None
    );
    assert!(fs.read(&log_path()).unwrap().is_some());
}

#[test]
fn r_3_10_1_observe_reports_what_is_on_disk_whoever_recorded_it() {
    // R-3.3.13, R-3.10.1: what the watcher reports for a path: the content's hash, and the
    // record only when the change was made outside any vault. Decision
    // 2026-11-30-the-watcher-reports-what-changed-on-disk.
    let (fs, vault) = new_vault();
    let inbox = p("Inbox.md");
    vault
        .write(&inbox, Some(&h(INBOX_MD)), &text("mine\n"), &claude())
        .unwrap();
    let seen = vault.observe(&inbox, &Actor::External).unwrap().unwrap();
    assert_eq!(
        (seen.path.clone(), seen.hash, seen.change),
        (inbox.clone(), Some(h("mine\n")), None)
    );
    // Removed through a vault: reported gone, nothing recorded again.
    vault
        .write(&inbox, Some(&h("mine\n")), &NewContent::Delete, &claude())
        .unwrap();
    let seen = vault.observe(&inbox, &Actor::External).unwrap().unwrap();
    assert_eq!((seen.hash, seen.change), (None, None));
    // Outside any vault: recorded, and the record comes with it.
    fs.write_atomic(&p("new.md"), b"new\n").unwrap();
    let seen = vault
        .observe(&p("new.md"), &Actor::External)
        .unwrap()
        .unwrap();
    assert_eq!(seen.hash, Some(h("new\n")));
    assert_eq!(seen.change.map(|c| c.op), Some(ChangeOp::Create));
    // Nothing to report: a file never there (a temporary file renamed away), `.allmend/local/`.
    assert_eq!(
        vault.observe(&p("gone.tmp"), &Actor::External).unwrap(),
        None
    );
    assert_eq!(
        vault
            .observe(&p(".allmend/local/x"), &Actor::External)
            .unwrap(),
        None
    );
    // After an overflow, every file is reported; only the outside change is recorded.
    fs.write_atomic(&p("new.md"), b"newer\n").unwrap();
    let all = vault.observe_all(&Actor::External).unwrap();
    assert!(
        all.iter()
            .any(|o| o.path == p("AGENTS.md") && o.change.is_none())
    );
    let recorded: Vec<_> = all.iter().filter(|o| o.change.is_some()).collect();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].path, p("new.md"));
    assert_eq!(recorded[0].hash, Some(h("newer\n")));
    // A removed file history knows is reported gone, as `observe` reports it: R-3.3.13 ("every
    // file reported") and decision 2026-11-30-the-watcher-reports-what-changed-on-disk ("every
    // path on disk or known to history") say the earlier expectation (not reported) was wrong.
    let gone = all.iter().find(|o| o.path == inbox).unwrap();
    assert_eq!((gone.hash, gone.change.clone()), (None, None));
    // Another process removes a file and records it during an overflow: still reported.
    let other = Vault::open(fs.clone(), env()).unwrap();
    other
        .write(
            &p("new.md"),
            Some(&h("newer\n")),
            &NewContent::Delete,
            &claude(),
        )
        .unwrap();
    let all = vault.observe_all(&Actor::External).unwrap();
    let gone = all.iter().find(|o| o.path == p("new.md")).unwrap();
    assert_eq!((gone.hash, gone.change.clone()), (None, None));
}

#[test]
fn r_3_3_13_a_path_that_is_a_folder_now_records_no_file() {
    // R-3.3.13, R-3.10.1: a watcher reports a path as gone and a folder of that name appears
    // before it is checked (`.allmend`, when history's appends recreate it after the vault folder
    // was removed): not a failure of the check. A file history knew there is recorded removed.
    let (fs, vault) = new_vault();
    assert_eq!(
        vault
            .record_external(&p(".allmend"), &Actor::External)
            .unwrap(),
        None
    );
    vault
        .write(&p("plan"), None, &text("a file\n"), &claude())
        .unwrap();
    fs.remove(&p("plan")).unwrap();
    fs.write_atomic(&p("plan/inside.md"), b"x\n").unwrap();
    let change = vault
        .record_external(&p("plan"), &Actor::External)
        .unwrap()
        .unwrap();
    assert_eq!(change.op, ChangeOp::Delete);
}

#[test]
fn r_3_3_13_watch_ignore_rules() {
    // R-3.3.13
    for ignored in [
        ".allmend/local/history/log.jsonl",
        ".git/HEAD",
        ".DS_Store",
        "notes/.a.md.swp",
        "notes/a.md~",
        "notes/.allmend-tmp-1-2",
        ".allmend/.hidden",
        "a/.obsidian/x.json",
    ] {
        assert!(is_watch_ignored(ignored), "{ignored}");
    }
    for watched in [
        ".allmend/config.toml",
        ".allmend/templates/t.md",
        "Inbox.md",
        "a/b.md",
        "a.b/c.md",
    ] {
        assert!(!is_watch_ignored(watched), "{watched}");
    }
}

#[test]
fn r_3_3_14_env_supplies_ids() {
    // R-3.3.14
    let (_, vault) = new_vault();
    let a = vault.id_gen().next_u64();
    let b = vault.id_gen().next_u64();
    assert_ne!(a, b);
    assert_eq!(vault.clock().now().to_string(), "2026-11-25T10:00:00Z");
    assert!(vault.fs().list().is_ok());
    let system = VaultEnv::system().unwrap();
    assert!(format!("{system:?}").contains("VaultEnv"));
}

#[test]
fn r_3_3_12_opening_a_vault_compacts_old_history() {
    // R-3.3.12, docs/decisions/2026-11-27-history-compaction-runs-at-vault-open-at-most-once-a-day.md:
    // regression, nothing ever ran compaction, so history grew without limit on every device.
    let (fs, vault) = new_vault();
    let note = p("notes/a.md");
    let mut expected = None;
    for i in 0..3 {
        let body = format!("v{i}\n");
        vault
            .write(&note, expected.as_ref(), &text(&body), &claude())
            .unwrap();
        expected = Some(h(&body));
    }
    let before = vault.history().records().unwrap().len();
    let reopened = Vault::open(fs.clone(), later()).unwrap();
    let after = reopened.history().records().unwrap();
    assert!(after.len() < before, "{before} -> {}", after.len());
    let merged = after.iter().find(|r| r.path == note).unwrap();
    assert_eq!((merged.before, merged.after), (None, Some(h("v2\n"))));
    // Once a day at most: the next open does not look again.
    assert_eq!(reopened.compact_history_if_due().unwrap(), None);
}

/// A merge note with one losing due date, as a sync merge where this side won writes it.
fn losing_due() -> crate::history::MergeNote {
    use crate::merge::{FieldResolution, Side, WinnerRule};
    crate::history::MergeNote {
        resolutions: vec![FieldResolution {
            task: "t-1".into(),
            field: "due".into(),
            winner: Side::Local,
            rule: WinnerRule::LaterEdit,
            kept: "@due(2026-12-02)".into(),
            lost: "@due(2026-12-01)".into(),
        }],
        ..crate::history::MergeNote::default()
    }
}

#[test]
fn r_3_4_24_a_merge_this_side_won_records_its_losing_values() {
    // R-3.4.24, docs/decisions/2026-11-27-the-sync-merge-records-its-losing-values-in-history.md:
    // the merged text is the file's text, so nothing is written, but a record with the same
    // before and after carries the note, after an outside edit not yet recorded.
    let (fs, vault) = new_vault();
    let a = p("a.md");
    let first = vault.write(&a, None, &text("v1\n"), &claude()).unwrap();
    let first = first.change().unwrap().clone();
    fs.write_atomic(&a, b"v2\n").unwrap();
    let before = vault.history().records().unwrap().len();
    let note = losing_due();
    let outcome = vault
        .write_merge(&a, Some(&h("v2\n")), "v2\n", &Actor::Cli, &note, &[])
        .unwrap();
    let records = vault.history().records().unwrap();
    assert_eq!(records.len(), before + 2, "{records:#?}");
    let (external, merged) = (&records[before], &records[before + 1]);
    assert_eq!(
        (
            &external.path,
            &external.actor,
            external.before,
            external.after
        ),
        (&a, &Actor::External, first.after, Some(h("v2\n")))
    );
    assert_eq!(
        (
            &merged.path,
            &merged.actor,
            merged.op,
            merged.before,
            merged.after
        ),
        (
            &a,
            &Actor::Cli,
            ChangeOp::Modify,
            Some(h("v2\n")),
            Some(h("v2\n"))
        )
    );
    assert_eq!(merged.merge.as_deref(), Some(&note));
    assert_eq!(outcome.change(), Some(merged));
    assert_eq!(
        vault.history().blob(&h("v2\n")).unwrap().as_deref(),
        Some(&b"v2\n"[..])
    );
    assert_eq!(fs.read(&a).unwrap().as_deref(), Some(&b"v2\n"[..]));
    // Nothing decided and nothing changed: nothing is written or recorded.
    let empty = crate::history::MergeNote::default();
    assert!(matches!(
        vault
            .write_merge(&a, Some(&h("v2\n")), "v2\n", &Actor::Cli, &empty, &[])
            .unwrap(),
        WriteOutcome::Unchanged { .. }
    ));
    assert_eq!(vault.history().records().unwrap().len(), before + 2);
    // A merge that changes the text: one ordinary record carrying the note.
    let changed = vault
        .write_merge(&a, Some(&h("v2\n")), "v3\n", &Actor::Cli, &note, &[])
        .unwrap();
    let changed = changed.change().unwrap();
    assert_eq!(
        (changed.before, changed.after, changed.merge.as_deref()),
        (Some(h("v2\n")), Some(h("v3\n")), Some(&note))
    );
    assert_eq!(vault.history().records().unwrap().len(), before + 3);
    assert_eq!(vault.read(&a).unwrap().unwrap().content, "v3\n");
}

#[test]
fn r_3_4_36_a_credited_merge_names_its_agent_co_author() {
    // R-3.4.36, R-3.9.14 (task app-sync/46): a device's merge that took in a local agent's own
    // work names the agent in this vault's history, both when it writes the file and when this
    // side won everything (the record with the same before and after); an agent's own merge
    // names no agent (R-3.9.14: agents never name agents).
    let (_fs, vault) = new_vault();
    let a = p("a.md");
    vault.write(&a, None, &text("v1\n"), &claude()).unwrap();
    let me = Actor::Device("laptop".into());
    let credit = Coauthorship::with_agents(Some(&me), vec![claude()], None).unwrap();
    let note = losing_due();
    let decided = Merged {
        merge: &note,
        conflicts: &[],
    };
    let merge = |expected: &str, text: &str, actor: &Actor| {
        vault
            .write_merge_credited(&a, Some(&h(expected)), text, actor, &decided, &credit)
            .unwrap()
            .change()
            .cloned()
            .unwrap()
    };
    let same = merge("v1\n", "v1\n", &me);
    assert_eq!(
        (same.before, same.after),
        (Some(h("v1\n")), Some(h("v1\n")))
    );
    assert_eq!(Coauthorship::of(&same), credit);
    let written = merge("v1\n", "v2\n", &me);
    assert_eq!(written.after, Some(h("v2\n")));
    assert_eq!(
        (written.coauthors.as_slice(), written.session.as_deref()),
        (&[claude()][..], None)
    );
    // Only a person's or a device's merge carries it.
    let by_agent = merge("v2\n", "v3\n", &claude());
    assert!(Coauthorship::of(&by_agent).is_empty(), "{by_agent:?}");
    // The uncredited form names nobody.
    let plain = vault
        .write_merge(&a, Some(&h("v3\n")), "v4\n", &me, &note, &[])
        .unwrap();
    assert_eq!(plain.change().unwrap().coauthors, Vec::<Actor>::new());
}

#[test]
fn r_3_3_12_a_failed_compaction_at_open_is_kept_for_the_caller() {
    // R-3.3.12, E9: regression, a compaction that failed at open was dropped unseen, so a
    // device whose history can't be compacted grew it for good without anyone knowing.
    let (fs, _) = new_vault();
    let test_fs = Arc::new(super::TestFs {
        inner: fs,
        ..super::TestFs::default()
    });
    *test_fs.fail.lock().unwrap() = Some(p(crate::history::COMPACTED_PATH));
    let vault = Vault::open(test_fs.clone(), env()).unwrap();
    assert!(
        matches!(vault.compaction_error(), Some(VaultError::Fs(_))),
        "{:?}",
        vault.compaction_error()
    );
    // The one warning every shell logs for it (E9).
    assert_eq!(
        vault.open_warnings(),
        [format!(
            "history compaction failed, history was left as it was: {}",
            vault.compaction_error().unwrap()
        )]
    );
    // The next open tries again, and has nothing to report.
    let vault = Vault::open(test_fs, env()).unwrap();
    assert_eq!(vault.compaction_error(), None);
    assert_eq!(vault.open_warnings(), Vec::<String>::new());
}

#[test]
fn r_3_3_60_opening_without_compaction_leaves_history_as_it_is() {
    // R-3.3.60: `allmend history compact` opens without the daily compaction, so it reports what
    // it compacted itself.
    let (fs, vault) = new_vault();
    let note = p("notes/a.md");
    vault.write(&note, None, &text("v0\n"), &claude()).unwrap();
    vault
        .write(&note, Some(&h("v0\n")), &text("v1\n"), &claude())
        .unwrap();
    let before = vault.history().records().unwrap();
    let reopened = Vault::open_without_compaction(fs, later()).unwrap();
    assert_eq!(reopened.history().records().unwrap(), before);
    assert!(
        reopened.compact_history_if_due().unwrap().is_some(),
        "still due"
    );
}

/// Starts renaming `plan` to `notes/Plan.md` with every rename from a temporary name failing, so
/// the case-only rename stops half way, as a crash between its two steps would leave it.
fn interrupt_case_rename(fs: &super::TestFs, vault: &Vault, plan: &VaultPath) {
    let hash = vault.read(plan).unwrap().unwrap().hash;
    fs.fail_temp_renames
        .store(true, std::sync::atomic::Ordering::SeqCst);
    vault
        .rename(plan, &p("notes/Plan.md"), &hash, &claude())
        .unwrap_err();
    fs.fail_temp_renames
        .store(false, std::sync::atomic::Ordering::SeqCst);
}

/// A `TestFs` vault with `Work/a.md`, `Work/b.md` and `Work/c.md`, and the moves that rename
/// `Work` to `work` with [`Vault::rename_folder_case_only`] (R-3.10.16).
type FolderMoves = Vec<(VaultPath, VaultPath, ContentHash)>;
fn folder_case_vault() -> (Arc<super::TestFs>, Vault, FolderMoves) {
    let fs = Arc::new(super::TestFs::default());
    let vault = Vault::init(fs.clone(), VaultConfig::default(), &Actor::System, env()).unwrap();
    let mut moves = Vec::new();
    for name in ["a", "b", "c"] {
        let (from, content) = (p(&format!("Work/{name}.md")), format!("# {name}\n"));
        vault
            .write(&from, None, &text(&content), &claude())
            .unwrap();
        moves.push((from, p(&format!("work/{name}.md")), h(&content)));
    }
    (fs, vault, moves)
}

/// The temporary name the `k`th file of a rename of the root folder `Work` gets.
fn folder_temp(k: usize, name: &str) -> VaultPath {
    p(&format!("{TEMP_MARKER}rename-{k}-{name}"))
}

/// Asserts that every file of `moves` is back at its old path with its content, nothing is
/// under its new path or a temporary name, the record is gone and history has `changes`.
fn folder_put_back(fs: &super::TestFs, vault: &Vault, moves: &FolderMoves, changes: usize) {
    for (k, (from, to, hash)) in moves.iter().enumerate() {
        assert_eq!(vault.read(from).unwrap().unwrap().hash, *hash, "{from}");
        assert!(fs.inner.read(to).unwrap().is_none(), "{to}");
        let temp = folder_temp(k, from.file_name());
        assert!(fs.inner.read(&temp).unwrap().is_none(), "{temp}");
    }
    assert!(fs.read(&p(CASE_RENAME_RECORD)).unwrap().is_none());
    assert_eq!(vault.history().records().unwrap().len(), changes);
}

/// Renames `Work` to `work` after `fail` has set up a storage failure, and asserts that it is
/// the storage's error and every file is back where it was, with nothing recorded (E13).
fn folder_case_fails(fail: impl FnOnce(&super::TestFs)) {
    let (fs, vault, moves) = folder_case_vault();
    let changes = vault.history().records().unwrap().len();
    fail(&fs);
    let e = vault.rename_folder_case_only(&p("Work"), &p("work"), &moves, &claude());
    assert!(matches!(e, Err(VaultError::Fs(_))), "{e:?}");
    folder_put_back(&fs, &vault, &moves, changes);
}

#[test]
fn r_3_10_16_a_folder_case_rename_whose_second_step_fails_part_way_puts_every_file_back() {
    // R-3.10.16: the second file cannot leave its temporary name, after the first has arrived
    // under `work/`: the first goes back to its temporary name, then all three back to `Work/`.
    folder_case_fails(|fs| *fs.fail_rename.lock().unwrap() = Some(folder_temp(1, "b.md")));
}

#[test]
fn r_3_10_16_a_folder_case_rename_whose_first_step_fails_part_way_puts_every_file_back() {
    // R-3.10.16: the second file cannot move out to its temporary name: the first, which did,
    // goes back to `Work/`, and the third never moved.
    folder_case_fails(|fs| *fs.fail_rename.lock().unwrap() = Some(p("Work/b.md")));
}

#[test]
fn r_3_10_16_a_folder_case_rename_whose_check_cannot_list_puts_every_file_back() {
    // R-3.10.16: every file arrived, but the listing that checks the new spelling fails: the
    // rename cannot be confirmed, so every file goes back.
    folder_case_fails(|fs| {
        fs.fail_list
            .store(true, std::sync::atomic::Ordering::SeqCst);
    });
}

#[test]
fn r_3_10_16_a_folder_case_rename_with_a_stale_hash_is_a_conflict_and_moves_nothing() {
    // R-3.10.16: a file changed since the caller read it is a conflict on that file; no file
    // moves and nothing is recorded.
    let (fs, vault, mut moves) = folder_case_vault();
    let changes = vault.history().records().unwrap().len();
    moves[1].2 = h("# not b\n");
    let r = vault
        .rename_folder_case_only(&p("Work"), &p("work"), &moves, &claude())
        .unwrap();
    assert!(
        matches!(&r, FolderCaseRename::Conflict(f) if *f == p("Work/b.md")),
        "{r:?}"
    );
    moves[1].2 = h("# b\n");
    folder_put_back(&fs, &vault, &moves, changes);
}

#[test]
fn r_3_10_16_a_folder_case_rename_never_touches_local_paths() {
    // R-3.3.1: `.allmend/local/` is not written through the vault's paths, either side of
    // a move.
    let (fs, vault, moves) = folder_case_vault();
    let changes = vault.history().records().unwrap().len();
    let local = p(".allmend/local/x.md");
    for bad in [
        (local.clone(), p("work/x.md"), h("x")),
        (p("Work/x.md"), local.clone(), h("x")),
    ] {
        let mut with = moves.clone();
        with.push(bad);
        assert_eq!(
            vault
                .rename_folder_case_only(&p("Work"), &p("work"), &with, &claude())
                .unwrap_err(),
            VaultError::LocalPath(local.clone())
        );
    }
    folder_put_back(&fs, &vault, &moves, changes);
}

#[test]
fn r_3_3_7_a_folder_case_rename_first_records_an_unrecorded_outside_edit() {
    // R-3.3.7, as for `Vault::rename`: a file another program changed and nobody recorded gets
    // an `External` change, with its blob, before the folder's renames.
    let (fs, vault, mut moves) = folder_case_vault();
    let before = vault.history().records().unwrap().len();
    fs.write_atomic(&moves[0].0, b"# a, edited\n").unwrap();
    moves[0].2 = h("# a, edited\n");
    let r = vault
        .rename_folder_case_only(&p("Work"), &p("work"), &moves, &claude())
        .unwrap();
    let FolderCaseRename::Renamed(renamed) = r else {
        panic!("{r:?}")
    };
    let records = vault.history().records().unwrap();
    let external = &records[before];
    assert_eq!(
        (&external.path, external.op, &external.actor),
        (&moves[0].0, ChangeOp::Modify, &Actor::External)
    );
    assert_eq!(external.after, Some(h("# a, edited\n")));
    assert_eq!(
        vault
            .history()
            .blob(&h("# a, edited\n"))
            .unwrap()
            .as_deref(),
        Some(&b"# a, edited\n"[..])
    );
    let ids: Vec<_> = records[before + 1..].iter().map(|r| &r.id).collect();
    assert_eq!(ids, renamed.iter().map(|r| &r.id).collect::<Vec<_>>());
    assert!(renamed.iter().all(|r| r.op == ChangeOp::Rename));
    assert_eq!(renamed[0].before, external.after);
    assert_eq!(
        vault.read(&p("work/a.md")).unwrap().unwrap().content,
        "# a, edited\n"
    );
}

/// Replaces (or with `NewContent::Delete`, removes) `AGENTS.md` as the agent `claude`.
fn overwrite_agents_md(vault: &Vault, content: &NewContent) {
    let old = vault.read(&p("AGENTS.md")).unwrap().unwrap();
    vault
        .write(&p("AGENTS.md"), Some(&old.hash), content, &claude())
        .unwrap();
}

/// `AGENTS.md` with an older version's managed block between the user's own text.
fn older_agents_md() -> String {
    format!(
        "Read this first.\n\n{GUIDE_START}\n<!-- allmend:guide-version 0 -->\n# Old guide\n{GUIDE_END}\n\n## Ours\n\nAsk Sam.\n"
    )
}

#[test]
fn r_3_3_72_open_refreshes_an_older_guide_block_as_system() {
    // R-3.3.72: a newer version opening the vault replaces only the managed block, as the actor
    // `system`; the text outside the markers is kept byte for byte, and a second open writes
    // nothing.
    let (fs, vault) = new_vault();
    overwrite_agents_md(&vault, &text(&older_agents_md()));
    drop(vault);
    let vault = Vault::open(fs.clone(), env()).unwrap();
    let now = vault.read(&p("AGENTS.md")).unwrap().unwrap().content;
    assert_eq!(
        now,
        format!("Read this first.\n\n{AGENTS_MD}\n## Ours\n\nAsk Sam.\n")
    );
    let agents = |vault: &Vault| {
        vault
            .history()
            .list(&ChangeFilter {
                path: Some(p("AGENTS.md")),
                ..Default::default()
            })
            .unwrap()
    };
    let records = agents(&vault);
    assert_eq!(records.last().unwrap().actor, Actor::System);
    assert_eq!(vault.open_warnings(), Vec::<String>::new());
    drop(vault);
    let vault = Vault::open(fs, env()).unwrap();
    assert_eq!(agents(&vault).len(), records.len());
    assert_eq!(vault.refresh_agents_guide().unwrap(), None);
}

/// Stores `role` as the member's role the server last reported, as a sync round does.
fn store_role(fs: &MemoryFs, role: Option<crate::sync::MemberRole>) {
    let mut state = crate::sync::SyncState::load(fs).unwrap();
    state.role = role;
    state.save(fs).unwrap();
}

#[test]
fn r_3_3_72_a_viewer_s_synced_vault_keeps_its_older_guide_block() {
    // R-3.3.72 (review question vault-core-vault-history#1): on a synced vault whose stored role
    // can't write, the open leaves the older block, records no history and warns of nothing;
    // an editor's, an owner's and a vault without a stored role (local, never synced) refresh.
    use crate::sync::MemberRole;
    let history_of = |vault: &Vault| {
        vault
            .history()
            .list(&ChangeFilter {
                path: Some(p("AGENTS.md")),
                ..Default::default()
            })
            .unwrap()
            .len()
    };
    let (fs, vault) = new_vault();
    overwrite_agents_md(&vault, &text(&older_agents_md()));
    let before = history_of(&vault);
    drop(vault);
    store_role(&fs, Some(MemberRole::Viewer));
    let vault = Vault::open(fs.clone(), env()).unwrap();
    assert_eq!(
        vault.read(&p("AGENTS.md")).unwrap().unwrap().content,
        older_agents_md()
    );
    assert_eq!(history_of(&vault), before);
    assert_eq!(vault.open_warnings(), Vec::<String>::new());
    assert!(vault.guide_error().is_none());
    assert_eq!(vault.refresh_agents_guide().unwrap(), None);
    drop(vault);
    for role in [Some(MemberRole::Editor), Some(MemberRole::Owner), None] {
        let (fs, vault) = new_vault();
        overwrite_agents_md(&vault, &text(&older_agents_md()));
        drop(vault);
        store_role(&fs, role);
        let vault = Vault::open(fs, env()).unwrap();
        assert_eq!(
            vault.read(&p("AGENTS.md")).unwrap().unwrap().content,
            format!("Read this first.\n\n{AGENTS_MD}\n## Ours\n\nAsk Sam.\n"),
            "{role:?}"
        );
    }
    // A sync state that can't be read refreshes as on a local vault, and is no guide error.
    let (fs, vault) = new_vault();
    overwrite_agents_md(&vault, &text(&older_agents_md()));
    drop(vault);
    fs.write_atomic(&p(crate::sync::STATE_PATH), b"not json")
        .unwrap();
    let vault = Vault::open(fs, env()).unwrap();
    assert_eq!(
        vault.read(&p("AGENTS.md")).unwrap().unwrap().content,
        format!("Read this first.\n\n{AGENTS_MD}\n## Ours\n\nAsk Sam.\n")
    );
    assert!(vault.guide_error().is_none());
}

#[test]
fn r_3_3_72_open_leaves_an_agents_md_without_markers_or_with_a_newer_block() {
    // R-3.3.72: only `init` writes the block; a file without markers, a newer version's block
    // and a missing file are left alone.
    for content in [
        "# Our own rules\n".to_owned(),
        format!("{GUIDE_START}\n<!-- allmend:guide-version 999 -->\n# Newer\n{GUIDE_END}\n"),
    ] {
        let (fs, vault) = new_vault();
        overwrite_agents_md(&vault, &text(&content));
        drop(vault);
        let vault = Vault::open(fs, env()).unwrap();
        assert_eq!(
            vault.read(&p("AGENTS.md")).unwrap().unwrap().content,
            content
        );
    }
    let (fs, vault) = new_vault();
    overwrite_agents_md(&vault, &NewContent::Delete);
    drop(vault);
    let vault = Vault::open(fs, env()).unwrap();
    assert!(vault.read(&p("AGENTS.md")).unwrap().is_none());
}

#[test]
fn r_3_3_72_a_failed_guide_refresh_never_stops_the_vault_opening() {
    // R-3.3.72, E9: on read-only storage the refresh fails; the vault opens anyway, the file is
    // left as it was and the failure is the open's last warning. Writable again, the next open
    // refreshes it and reports nothing.
    let fs = Arc::new(super::TestFs::default());
    let vault = Vault::init(fs.clone(), VaultConfig::default(), &Actor::System, env()).unwrap();
    overwrite_agents_md(&vault, &text(&older_agents_md()));
    drop(vault);
    fs.read_only
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let vault = Vault::open(fs.clone(), env()).unwrap();
    let error = vault.guide_error().unwrap();
    assert!(matches!(error, VaultError::Fs(_)), "{error:?}");
    let warning =
        format!("refreshing the guide in AGENTS.md failed, it was left as it was: {error}");
    assert_eq!(vault.open_warnings().last(), Some(&warning));
    assert_eq!(
        vault.read(&p("AGENTS.md")).unwrap().unwrap().content,
        older_agents_md()
    );
    fs.read_only
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let vault = Vault::open(fs, env()).unwrap();
    assert!(vault.guide_error().is_none());
    assert_eq!(vault.open_warnings(), Vec::<String>::new());
    assert!(
        vault
            .read(&p("AGENTS.md"))
            .unwrap()
            .unwrap()
            .content
            .contains(AGENTS_MD)
    );
}

#[test]
fn r_3_3_72_open_leaves_an_agents_md_that_is_not_text() {
    // R-3.3.72: an `AGENTS.md` that is not UTF-8 has no block to refresh; it is left byte for
    // byte, and that is no failure to report.
    let bytes = vec![0xff, 0xfe, b'\n', 0x80];
    let (fs, vault) = new_vault();
    overwrite_agents_md(&vault, &NewContent::Bytes(bytes.clone()));
    drop(vault);
    let vault = Vault::open(fs.clone(), env()).unwrap();
    assert_eq!(fs.read(&p("AGENTS.md")).unwrap().unwrap(), bytes);
    assert_eq!(vault.refresh_agents_guide().unwrap(), None);
    assert!(vault.guide_error().is_none());
    assert_eq!(vault.open_warnings(), Vec::<String>::new());
}

#[test]
fn r_3_3_72_a_guide_refresh_keeps_an_agents_md_changed_meanwhile() {
    // R-3.3.72, never lose an edit: when `AGENTS.md` changes between the refresh's read and its
    // write, the newer text is kept, nothing is recorded as `system`, and it is no failure.
    let fs = Arc::new(super::TestFs::default());
    let vault = Vault::init(fs.clone(), VaultConfig::default(), &Actor::System, env()).unwrap();
    overwrite_agents_md(&vault, &text(&older_agents_md()));
    drop(vault);
    // Read-only at the open, so the open's own refresh fails and the file stays older.
    fs.read_only
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let vault = Vault::open(fs.clone(), env()).unwrap();
    fs.read_only
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let records = |vault: &Vault| {
        vault
            .history()
            .list(&ChangeFilter {
                path: Some(p("AGENTS.md")),
                ..Default::default()
            })
            .unwrap()
    };
    let before = records(&vault);
    // The refresh's own read passes; the write's re-read finds the user's newer edit.
    fs.on_later_read("AGENTS.md", 1, "AGENTS.md", "# Edited meanwhile\n");
    assert_eq!(vault.refresh_agents_guide().unwrap(), None);
    assert_eq!(
        vault.read(&p("AGENTS.md")).unwrap().unwrap().content,
        "# Edited meanwhile\n"
    );
    // The outside edit is recorded as found, as `external`; nothing as `system`.
    let after = records(&vault);
    assert_eq!(after[..before.len()], before[..]);
    let added: Vec<_> = after[before.len()..].iter().map(|r| &r.actor).collect();
    assert_eq!(added, [&Actor::External]);
}

/// A `TestFs` vault named Personal, its `config.toml` with a comment and another agent's table.
fn agent_vault() -> (Arc<super::TestFs>, Vault) {
    let fs = Arc::new(super::TestFs::default());
    let vault = Vault::init(
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        &Actor::System,
        env(),
    )
    .unwrap();
    (fs, vault)
}

fn config_text(fs: &super::TestFs) -> String {
    String::from_utf8(fs.inner.read(&p(CONFIG_PATH)).unwrap().unwrap()).unwrap()
}

fn config_records(vault: &Vault) -> Vec<ChangeRecord> {
    vault
        .history()
        .list(&ChangeFilter {
            path: Some(p(CONFIG_PATH)),
            ..Default::default()
        })
        .unwrap()
}

fn teal() -> AgentChange {
    AgentChange {
        color: KeyChange::Set(AgentColor::Teal),
        ..AgentChange::default()
    }
}

#[test]
fn r_3_3_88_edit_agent_retries_on_the_text_another_program_wrote_in_between() {
    // R-3.3.88: the compare-and-swap write is retried on the new text when another program
    // wrote the file between the read and the write; both changes stay.
    let (fs, vault) = agent_vault();
    let before = config_records(&vault).len();
    let theirs = format!(
        "{}\n# theirs\n[agents.copilot]\nclaim = \"unassigned\"\n",
        config_text(&fs)
    );
    // The edit's own read passes; the write's re-read finds the other program's text.
    fs.on_later_read(CONFIG_PATH, 1, CONFIG_PATH, &theirs);
    let record = vault.edit_agent("claude", &teal(), &claude()).unwrap();
    assert!(record.is_some(), "the edit was written");
    let text = config_text(&fs);
    assert!(text.starts_with(&theirs), "their text kept: {text}");
    assert!(text.contains("[agents.claude]\ncolor = \"teal\""), "{text}");
    // Taken in as the vault's settings, both their key and the edit.
    let config = vault.config();
    assert_eq!(config.claim_mode("copilot"), ClaimMode::Unassigned);
    assert_eq!(config.agent_color("claude"), AgentColor::Teal);
    // Their version as found (`external`), then the edit, once, by the caller.
    let added: Vec<Actor> = config_records(&vault)[before..]
        .iter()
        .map(|r| r.actor.clone())
        .collect();
    assert_eq!(added, [Actor::External, claude()]);
}

#[test]
fn r_3_3_88_edit_agent_gives_up_as_busy_when_the_file_keeps_changing() {
    // R-3.3.88, R-3.10.33: a file another program keeps writing is `Busy` after the retries,
    // and nothing of the edit is written.
    let (fs, vault) = agent_vault();
    let before = config_records(&vault).len();
    *fs.churn.lock().unwrap() = Some(p(CONFIG_PATH));
    let err = vault.edit_agent("claude", &teal(), &claude()).unwrap_err();
    *fs.churn.lock().unwrap() = None;
    assert!(
        matches!(err, VaultError::Busy(ref path) if path.as_str() == CONFIG_PATH),
        "{err:?}"
    );
    assert!(!config_text(&fs).contains("[agents.claude]"));
    assert!(
        config_records(&vault)[before..]
            .iter()
            .all(|r| r.actor == Actor::External),
        "only the other program's versions are recorded"
    );
    assert_eq!(
        vault.config().agent_color("claude"),
        AgentColor::generated("claude")
    );
}

#[test]
fn r_3_3_97_opening_a_vault_prunes_reads_older_than_30_days() {
    // R-3.3.97: the read log keeps history's 30 days; opening the vault removes older day files.
    let dir = tempfile::tempdir().unwrap();
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::new(dir.path()));
    Vault::init(
        Arc::clone(&fs),
        VaultConfig::new("Personal", "UTC"),
        &Actor::System,
        env(),
    )
    .unwrap();
    let read = |day: &str| reads::Read {
        time: format!("{day}T10:00:00Z").parse().unwrap(),
        actor: "agent:claude".into(),
        instance: None,
        kind: reads::ReadKind::Note,
        path: Some("Inbox.md".into()),
        id: None,
        task: None,
    };
    reads::record(fs.as_ref(), &read("2026-12-01")).unwrap();
    reads::record(fs.as_ref(), &read("2027-01-09")).unwrap();
    let _reopened = Vault::open(Arc::clone(&fs), later()).unwrap();
    let days: Vec<String> = reads::day_files(fs.as_ref())
        .into_iter()
        .map(|(d, _)| d)
        .collect();
    assert_eq!(days, ["2027-01-09"]);
}

#[test]
fn r_3_3_111_an_agent_s_writes_record_its_details_others_and_the_watcher_s_do_not() {
    // R-3.3.111: the write path records the client and model beside an agent actor only; a
    // version the watcher finds on disk carries none (assumed 2026-12-02, not confirmed).
    let (fs, vault) = new_vault();
    let inbox = p("Inbox.md");
    let details = crate::history::AgentDetails {
        client: Some("claude-code".into()),
        client_version: Some("2.1.3".into()),
        model: Some("claude-opus-4-5".into()),
    };
    vault.set_agent_details(Some(details.clone()));
    let mine = vault
        .write(&inbox, Some(&h(INBOX_MD)), &text("mine\n"), &claude())
        .unwrap();
    let WriteOutcome::Written(record) = mine else {
        panic!("{mine:?}")
    };
    assert_eq!(record.agent.as_deref(), Some(&details));
    let back = vault.history().list(&ChangeFilter::default()).unwrap();
    assert_eq!(back.last().unwrap().agent.as_deref(), Some(&details));
    // A person's write in the same vault records none.
    let theirs = vault
        .write(
            &inbox,
            Some(&h("mine\n")),
            &text("theirs\n"),
            &Actor::User("sam".into()),
        )
        .unwrap();
    let WriteOutcome::Written(record) = theirs else {
        panic!("{theirs:?}")
    };
    assert_eq!(record.agent, None);
    // An edit the watcher finds, even attributed to an agent, records none.
    fs.write_atomic(&inbox, b"typed\n").unwrap();
    let seen = vault.record_external(&inbox, &claude()).unwrap().unwrap();
    assert_eq!(seen.agent, None);
    // A scope sets details for its lifetime and puts back the previous ones; `None` keeps them.
    let other = crate::history::AgentDetails {
        model: Some("other".into()),
        ..crate::history::AgentDetails::default()
    };
    {
        let _scope = vault.agent_details_scope(Some(other.clone()));
        assert_eq!(vault.agent_details(), Some(other));
    }
    assert_eq!(vault.agent_details(), Some(details.clone()));
    {
        let _scope = vault.agent_details_scope(None);
        assert_eq!(vault.agent_details(), Some(details));
    }
    vault.set_agent_details(Some(crate::history::AgentDetails::default()));
    assert_eq!(vault.agent_details(), None);
}

/// The co-authors and session the newest record of `path` names.
fn credit_of(vault: &Vault, path: &str) -> Coauthorship {
    let records = vault.history().list(&ChangeFilter::default()).unwrap();
    let record = records.iter().rev().find(|r| r.path == p(path)).unwrap();
    Coauthorship::of(record)
}

fn session_credit(session: &str, coauthors: &[&str]) -> Coauthorship {
    Coauthorship::new(
        None,
        coauthors.iter().map(|c| Actor::User((*c).into())).collect(),
        Some(session.into()),
    )
    .unwrap()
}

// R-3.6.177: a live session's write names its credit only on that write and only when a person
// made it; writes made meanwhile from another clone of the vault, on another thread, never pick
// it up (the credit travels with the write, not on the shared vault).
#[test]
fn r_3_6_177_a_credited_write_names_its_credit_and_no_other_write_does() {
    let (_, vault) = new_vault();
    let credit = session_credit("s-1", &["sam"]);
    let other = vault.clone();
    let writer = std::thread::spawn(move || {
        let mut current = None;
        for i in 0..50 {
            let out = other
                .write(
                    &p("b.md"),
                    current.as_ref(),
                    &text(&format!("{i}\n")),
                    &Actor::App,
                )
                .unwrap();
            let WriteOutcome::Written(r) = out else {
                panic!("{out:?}")
            };
            assert!(r.coauthors.is_empty() && r.session.is_none(), "{r:?}");
            current = r.after;
        }
    });
    let mut current = None;
    for i in 0..50 {
        let out = vault
            .write_credited(
                &p("a.md"),
                current.as_ref(),
                &text(&format!("{i}\n")),
                &Actor::App,
                &credit,
            )
            .unwrap();
        let WriteOutcome::Written(r) = out else {
            panic!("{out:?}")
        };
        assert_eq!(Coauthorship::of(&r), credit);
        current = r.after;
    }
    writer.join().unwrap();
    // Another program's, the core's own and an agent's writes never carry a session's credit.
    for (i, actor) in [Actor::External, Actor::System, claude()]
        .iter()
        .enumerate()
    {
        let path = format!("c{i}.md");
        vault
            .write_credited(&p(&path), None, &text("x\n"), actor, &credit)
            .unwrap();
        assert!(credit_of(&vault, &path).is_empty(), "{actor}");
    }
    // A person's, a device's and the CLI's do.
    for (i, actor) in [
        Actor::User("ana".into()),
        Actor::Device("d1".into()),
        Actor::Cli,
    ]
    .iter()
    .enumerate()
    {
        let path = format!("d{i}.md");
        vault
            .write_credited(&p(&path), None, &text("x\n"), actor, &credit)
            .unwrap();
        assert_eq!(credit_of(&vault, &path), credit, "{actor}");
    }
    // The next plain write names nothing.
    vault
        .write(&p("e.md"), None, &text("x\n"), &Actor::App)
        .unwrap();
    assert!(credit_of(&vault, "e.md").is_empty());
}

// R-3.6.177, R-3.3.111: a received write or rename names the credit it was pushed with, and
// nothing when it came with none, never this vault's agent details.
#[test]
fn r_3_6_177_a_received_change_names_only_the_credit_it_came_with() {
    let (_, vault) = new_vault();
    let pushed = session_credit("s-2", &["bo"]);
    let _details = vault.agent_details_scope(Some(AgentDetails {
        model: Some("m".into()),
        ..AgentDetails::default()
    }));
    let out = vault
        .write_received(
            &p("a.md"),
            None,
            &text("x\n"),
            &Actor::User("sam".into()),
            &pushed,
        )
        .unwrap();
    let WriteOutcome::Written(r) = out else {
        panic!("{out:?}")
    };
    assert_eq!(Coauthorship::of(&r), pushed);
    vault
        .write_received(
            &p("b.md"),
            None,
            &text("y\n"),
            &claude(),
            &Coauthorship::default(),
        )
        .unwrap();
    let records = vault.history().list(&ChangeFilter::default()).unwrap();
    let b = records.iter().rev().find(|r| r.path == p("b.md")).unwrap();
    assert!(Coauthorship::of(b).is_empty() && b.agent.is_none(), "{b:?}");
    vault
        .rename_received(
            &p("a.md"),
            &p("c.md"),
            &h("x\n"),
            &Actor::User("sam".into()),
            &pushed,
        )
        .unwrap();
    assert_eq!(credit_of(&vault, "c.md"), pushed);
}
