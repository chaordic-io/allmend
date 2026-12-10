// SPDX-License-Identifier: AGPL-3.0-or-later
//! Starter templates (R-3.1.88, R-3.3.3, R-3.3.98, R-3.10.50; docs/proposals/starter-templates.md):
//! a new vault gets them in its creator's language; "add starter templates" writes only the
//! missing ones; the daily-note button uses the Daily note.

use super::files::{apply, text, undo_all};
use super::*;
use crate::history::ChangeFilter;
use crate::vault::starter::{STARTER_COUNT, starter_set};

/// A new vault with the starter templates of `locale`, as the apps create one.
fn created(locale: &str) -> (Session, Arc<MemoryFs>) {
    let fs = Arc::new(MemoryFs::new());
    let s = Session::init_with_starters(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        locale,
        &APP,
        env(),
    )
    .unwrap()
    .with_now(now());
    (s, fs)
}

fn template_paths(s: &Session) -> Vec<String> {
    let mut paths: Vec<String> = s
        .templates()
        .into_iter()
        .map(|t| t.path.to_string())
        .collect();
    paths.sort();
    paths
}

fn add_starters(s: &mut Session, locale: &str) -> ApplyResult {
    apply(
        s,
        Op::AddStarterTemplates {
            locale: locale.into(),
        },
    )
}

#[test]
fn r_3_3_3_a_new_vault_gets_the_eight_starters_in_its_language() {
    // R-3.3.3, R-3.1.88: eight template notes in the templates folder, the set's texts byte for
    // byte, each a change by the creator; the picker lists them by their headings.
    for locale in ["en-US", "de-CH", "fi"] {
        let (s, fs) = created(locale);
        let set = starter_set(locale);
        let listed = s.templates();
        assert_eq!(listed.len(), STARTER_COUNT, "{locale}");
        for t in &set.templates {
            let path = vp(&format!("templates/{}", t.file_name()));
            let stored = fs.read(&path).unwrap().unwrap();
            assert_eq!(String::from_utf8(stored).unwrap(), t.text, "{locale}");
            let changes = s
                .changes(&ChangeFilter {
                    path: Some(path.clone()),
                    ..ChangeFilter::default()
                })
                .unwrap();
            assert_eq!(changes.len(), 1, "{path}");
            assert_eq!(changes[0].actor, APP);
        }
        // Their tasks are no tasks of the vault (R-3.1.75): nothing in Today or Upcoming.
        assert_eq!(
            super::templates::all_tasks(&s),
            Vec::<String>::new(),
            "{locale}"
        );
    }
    let (s, _) = created("en-US");
    let titles: Vec<String> = s.templates().into_iter().map(|t| t.title).collect();
    assert!(titles.contains(&"1:1 notes".to_owned()), "{titles:?}");
    // `Session::init` alone (tests, tools) writes none.
    let (bare, _) = session(&[]);
    assert_eq!(bare.templates(), Vec::new());
}

#[test]
fn r_3_3_3_a_new_vaults_starters_are_lint_clean() {
    // R-3.1.88, R-3.1.54: a vault just created has nothing to report about its templates.
    let (s, _) = created("en-GB");
    let found = crate::lint::lint_vault(
        &crate::ops::NoteSet::from_refs(s.notes(), s.config().inbox.clone()),
        &[],
        &s.config().attachments,
        &s.config().statuses(),
        Some(&s.config().templates()),
    );
    assert_eq!(found, Vec::new());
}

#[test]
fn r_3_10_50_add_starter_templates_writes_only_the_missing_ones() {
    // R-3.10.50: a vault with its own `Meeting notes` (another letter case, in a subfolder) and
    // a note named like the Daily note outside the templates folder gets the other seven; its
    // note is never overwritten; undo takes all seven back.
    let mine = "# My meetings\n";
    let (mut s, fs) = session(&[
        ("templates/work/meeting NOTES.md", mine),
        ("Daily note.md", "# Not a template\n"),
    ]);
    let r = add_starters(&mut s, "en-US");
    assert_eq!(r.files.len(), STARTER_COUNT - 1);
    assert_eq!(r.changes.len(), STARTER_COUNT - 1);
    assert_eq!(text(&s, "templates/work/meeting NOTES.md"), mine);
    assert!(
        fs.read(&vp("templates/Meeting notes.md"))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        text(&s, "templates/Daily note.md"),
        starter_set("en").daily().text
    );
    assert_eq!(text(&s, "Daily note.md"), "# Not a template\n");
    // Asked again, nothing is missing and nothing is written.
    let again = add_starters(&mut s, "en-US");
    assert_eq!(again.files, Vec::new());
    assert_eq!(again.change, None);
    undo_all(&mut s, &r);
    assert_eq!(template_paths(&s), ["templates/work/meeting NOTES.md"]);
}

#[test]
fn r_3_10_50_a_deleted_starter_stays_deleted_until_asked_for() {
    // R-3.1.88: nothing writes a starter again except init and the explicit command; opening
    // the vault again does not.
    let (mut s, fs) = created("de-DE");
    apply(
        &mut s,
        Op::DeleteNote {
            path: vp("templates/Wochenrückblick.md"),
        },
    );
    let reopened = Session::open("v1", fs.clone(), env()).unwrap();
    assert_eq!(reopened.templates().len(), STARTER_COUNT - 1);
    assert!(
        fs.read(&vp("templates/Wochenrückblick.md"))
            .unwrap()
            .is_none()
    );
    // Another language's set adds its own names, as asked.
    let mut s = reopened.with_now(now());
    let r = add_starters(&mut s, "de-DE");
    assert_eq!(
        r.files
            .iter()
            .map(|f| f.path.to_string())
            .collect::<Vec<_>>(),
        ["templates/Wochenrückblick.md"]
    );
}

#[test]
fn r_3_10_50_the_templates_folder_is_written_as_it_is_spelt() {
    // R-3.10.50: a folder `Templates/` holding templates (the setting is `templates`, letter
    // case ignored) gets the starters, not a second folder.
    let (mut s, _) = session(&[("Templates/Mine.md", "# Mine\n")]);
    add_starters(&mut s, "en-US");
    let paths = template_paths(&s);
    assert_eq!(paths.len(), STARTER_COUNT + 1);
    assert!(
        paths.iter().all(|p| p.starts_with("Templates/")),
        "{paths:?}"
    );
    // A configured folder is used, too.
    let mut config = VaultConfig::new("Personal", "UTC");
    config.templates = Some(vp("Vorlagen"));
    let (mut s, _) = session_configured(Arc::new(MemoryFs::new()), config, &[]);
    add_starters(&mut s, "de-CH");
    assert!(template_paths(&s).contains(&"Vorlagen/Sitzungsnotizen.md".to_owned()));
    assert_eq!(s.summary().templates, "Vorlagen");
}

#[test]
fn r_3_3_98_the_daily_note_button_uses_the_starter_daily_note() {
    // R-3.3.98: without `daily_template`, the templates folder's starter Daily note (by file
    // name, any locale) makes the day's note, titled with its date; renamed away, it is no
    // longer used and the date heading is written.
    let (mut s, _) = created("sv");
    let r = apply(
        &mut s,
        Op::OpenDailyNote {
            date: Some(date(2026, 12, 3)),
        },
    );
    assert_eq!(r.created, Some(vp("daily/2026-12-03.md")));
    let day = text(&s, "daily/2026-12-03.md");
    let expected = starter_set("sv")
        .daily()
        .text
        .replacen("# Dagsanteckning\n", "# 2026-12-03\n", 1)
        .replace("{{cursor}}", "");
    assert_eq!(day, expected);
    apply(
        &mut s,
        Op::RenameNote {
            path: vp("templates/Dagsanteckning.md"),
            to: vp("templates/Min dag.md"),
        },
    );
    apply(
        &mut s,
        Op::OpenDailyNote {
            date: Some(date(2026, 12, 4)),
        },
    );
    assert_eq!(text(&s, "daily/2026-12-04.md"), "# 2026-12-04\n");
}

#[test]
fn r_3_3_98_a_set_daily_template_wins_over_the_starter() {
    // R-3.3.98: `daily_template` names the template; the starter is only the fallback.
    let mut config = VaultConfig::new("Personal", "UTC");
    config.daily_template = Some(vp("templates/Mine.md"));
    let (mut s, _) = session_configured(
        Arc::new(MemoryFs::new()),
        config,
        &[("templates/Mine.md", "# Mine\n\nMy day\n")],
    );
    add_starters(&mut s, "en-US");
    apply(
        &mut s,
        Op::OpenDailyNote {
            date: Some(date(2026, 12, 3)),
        },
    );
    assert_eq!(text(&s, "daily/2026-12-03.md"), "# 2026-12-03\n\nMy day\n");
}

/// Adds the en-US starters and checks all eight went into `Templates/`, the folder as spelt.
fn all_starters_go_into_capital_templates(s: &mut Session) {
    let r = add_starters(s, "en-US");
    assert_eq!(r.files.len(), STARTER_COUNT);
    let paths = template_paths(s);
    assert!(
        paths.iter().all(|p| p.starts_with("Templates/")),
        "{paths:?}"
    );
}

#[test]
fn r_3_10_50_an_empty_templates_folder_gets_the_starters_as_it_is_spelt() {
    // R-3.10.50, R-3.10.15: an empty `Templates/` (the setting is `templates`) is the folder the
    // starters go into; no `templates/` twin is made beside it.
    let (mut s, fs) = session(&[]);
    apply(
        &mut s,
        Op::CreateFolder {
            path: "Templates".into(),
        },
    );
    all_starters_go_into_capital_templates(&mut s);
    assert!(
        fs.read(&vp("templates/Meeting notes.md"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn r_3_10_50_a_templates_folder_holding_only_an_attachment_gets_the_starters() {
    // R-3.10.50, R-3.10.16: `Templates/` holds only `logo.png`; the starters go in it, on
    // storage that keeps case and on storage that folds it (where `templates/` was refused).
    fn check<F: Fs + 'static>(fs: Arc<F>) {
        let (mut s, fs) = session_on(fs, &[]);
        fs.write_atomic(&vp("Templates/logo.png"), b"logo").unwrap();
        s.file_changed(&[vp("Templates/logo.png")]).unwrap();
        all_starters_go_into_capital_templates(&mut s);
    }
    check(Arc::new(MemoryFs::new()));
    check(Arc::new(crate::vault::FoldingFs::default()));
}

#[test]
fn r_3_3_3_init_writes_starters_into_the_folder_as_spelt_and_only_those_missing() {
    // R-3.3.3, R-3.1.88, R-3.10.50: a folder made a vault that already has
    // `Templates/Daily note.md` keeps it, gets no second Daily note and no `templates/` twin;
    // the other seven land in `Templates/`, and history records the paths the disk has.
    fn check<F: Fs + 'static>(fs: &Arc<F>) {
        let mine = "# My day\n";
        fs.write_atomic(&vp("Templates/Daily note.md"), mine.as_bytes())
            .unwrap();
        let s = Session::init_with_starters(
            "v1",
            fs.clone(),
            VaultConfig::new("Personal", "UTC"),
            "en-US",
            &APP,
            env(),
        )
        .unwrap();
        let paths = template_paths(&s);
        assert_eq!(paths.len(), STARTER_COUNT, "{paths:?}");
        assert!(
            paths.iter().all(|p| p.starts_with("Templates/")),
            "{paths:?}"
        );
        assert_eq!(text(&s, "Templates/Daily note.md"), mine);
        let recorded = s
            .changes(&ChangeFilter {
                path: Some(vp("Templates/Meeting notes.md")),
                ..ChangeFilter::default()
            })
            .unwrap();
        assert_eq!(recorded.len(), 1);
    }
    check(&Arc::new(MemoryFs::new()));
    check(&Arc::new(crate::vault::FoldingFs::default()));
}

#[test]
fn r_3_6_149_a_vault_made_without_the_starters_has_no_templates_folder_until_asked() {
    // R-3.6.149, R-3.3.3, R-3.6.146 (docs/decisions/
    // 2026-12-10-new-vaults-ask-whether-to-add-the-starter-templates-without-.md): unticked,
    // the vault gets everything `init` writes but the starters, and no templates folder at all,
    // not even an empty one; "Add starter templates" later makes the folder with all eight.
    let fs = Arc::new(MemoryFs::new());
    let mut s = Session::init_choosing_starters(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        None,
        &APP,
        env(),
    )
    .unwrap()
    .with_now(now());
    // The layout of a vault made with no starters at all (pinned by
    // vault::tests::r_3_3_3_init_creates_the_layout).
    let plain = Arc::new(MemoryFs::new());
    Session::init(
        "v2",
        plain.clone(),
        VaultConfig::new("Personal", "UTC"),
        &APP,
        env(),
    )
    .unwrap();
    assert_eq!(fs.list().unwrap().files, plain.list().unwrap().files);
    assert!(
        fs.list()
            .unwrap()
            .files
            .iter()
            .any(|p| p.as_str() == "AGENTS.md")
    );
    assert_eq!(fs.shown_empty_folders().unwrap(), Vec::<VaultPath>::new());
    assert_eq!(template_paths(&s), Vec::<String>::new());
    let r = add_starters(&mut s, "fr");
    assert_eq!(r.files.len(), STARTER_COUNT);
    let paths = template_paths(&s);
    assert_eq!(paths.len(), STARTER_COUNT, "{paths:?}");
    assert!(
        paths.iter().all(|p| p.starts_with("templates/")),
        "{paths:?}"
    );
    assert!(
        starter_set("fr")
            .templates
            .iter()
            .all(|t| paths.contains(&format!("templates/{}", t.file_name()))),
        "{paths:?}"
    );
}

#[test]
fn r_3_6_149_choosing_the_starters_writes_them_as_init_with_starters_does() {
    // R-3.6.149: ticked (the default), the vault is the one `init_with_starters` makes.
    let (with, _) = created("de-CH");
    let fs = Arc::new(MemoryFs::new());
    let chosen = Session::init_choosing_starters(
        "v1",
        fs,
        VaultConfig::new("Personal", "UTC"),
        Some("de-CH"),
        &APP,
        env(),
    )
    .unwrap();
    assert_eq!(template_paths(&chosen), template_paths(&with));
    assert_eq!(template_paths(&chosen).len(), STARTER_COUNT);
}
