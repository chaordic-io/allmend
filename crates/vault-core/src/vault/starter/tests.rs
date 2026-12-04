// SPDX-License-Identifier: AGPL-3.0-or-later
//! The starter templates (R-3.1.88): every template in every locale, expanded as a new note
//! would be, is a clean note of the format; and the sets are complete and chosen by locale.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use jiff::civil::{Date, Time, date};
use proptest::prelude::*;

use super::{
    STARTER_COUNT, STARTER_SETS, StarterSet, is_starter_daily_note, missing_starters,
    starter_paths, starter_set, templates_folder_as_spelt,
};
use crate::format::ParsedNote;
use crate::format::template::{TemplateVars, expand_template};
use crate::lint::lint;
use crate::ops::NoteSet;
use crate::paths::VaultPath;

const TITLE: &str = "Kick-off";

/// `template` expanded into a new note titled [`TITLE`] for `day` at `time`, at `notes/<name>`.
fn expanded(name: &str, text: &str, day: Date, time: Time) -> ParsedNote {
    let vars = TemplateVars {
        title: TITLE.to_owned(),
        date: day,
        time,
    };
    let path = VaultPath::new(&format!("notes/{name}.md")).unwrap();
    ParsedNote::parse(path, expand_template(text, &vars).text)
}

/// R-3.1.88: the expanded note parses, writes back unchanged, lints with no diagnostic at all
/// (no error, warning or information) and has no task without a title; every `{{…}}` is filled
/// in.
fn check_clean(set: &StarterSet, day: Date, time: Time) {
    for t in &set.templates {
        let note = expanded(t.name, t.text, day, time);
        let at = format!("{} {}", set.locale, t.name);
        assert_eq!(note.apply(&[]).unwrap(), note.source(), "{at}: round trip");
        assert!(!note.source().contains("{{"), "{at}: a variable is left");
        assert!(note.source().starts_with(&format!("# {TITLE}\n")), "{at}");
        let notes = [note.clone()];
        let found = lint(
            &NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap()),
            &[],
        );
        assert_eq!(found, Vec::new(), "{at}: lint");
        for task in &note.tasks {
            assert!(
                !task.title.trim().is_empty(),
                "{at}: a task without a title"
            );
        }
    }
}

#[test]
fn r_3_1_88_every_starter_expands_to_a_clean_note() {
    // R-3.1.88
    let time = Time::constant(9, 30, 0, 0);
    for set in &STARTER_SETS {
        check_clean(set, date(2026, 12, 3), time);
        // The end of a month and of a leap year's February.
        check_clean(set, date(2028, 2, 29), time);
    }
}

#[test]
fn r_3_1_88_the_dates_are_the_days_the_template_names() {
    // R-3.1.88, R-3.1.76: the meeting's action is due in a week, the brief's milestones in two
    // weeks and a month, the weekly review spans the last seven days.
    let day = date(2026, 12, 3);
    for set in &STARTER_SETS {
        let due = |i: usize| -> Vec<String> {
            let t = &set.templates[i];
            let note = expanded(t.name, t.text, day, Time::midnight());
            note.tasks
                .iter()
                .filter_map(|task| task.token("due").and_then(|d| d.value.clone()))
                .collect()
        };
        assert_eq!(due(0), ["2026-12-10"], "{} meeting", set.locale);
        assert_eq!(due(1), Vec::<String>::new(), "{} daily", set.locale);
        assert_eq!(
            due(2),
            ["2026-12-17", "2027-01-02"],
            "{} project",
            set.locale
        );
        assert_eq!(due(5), ["2026-12-10"; 3], "{} weekly", set.locale);
        assert_eq!(due(6), ["2026-12-10"], "{} 1:1", set.locale);
        let weekly = expanded(
            set.templates[5].name,
            set.templates[5].text,
            day,
            Time::midnight(),
        );
        assert!(weekly.source().contains("2026-11-27") && weekly.source().contains("2026-12-03"));
        let meeting = expanded(
            set.templates[0].name,
            set.templates[0].text,
            day,
            Time::midnight(),
        );
        assert!(
            meeting.source().contains("2026-12-03 00:00"),
            "{}",
            set.locale
        );
    }
}

#[test]
fn r_3_1_88_the_agent_brief_is_one_task_named_for_the_note_with_a_context_list() {
    // R-3.1.88, R-3.1.72: the task is the note's name; its `Context:` list is the format's,
    // written in English as the format says; there is no empty Outcome waiting to be read.
    for set in &STARTER_SETS {
        let t = &set.templates[3];
        let note = expanded(t.name, t.text, date(2026, 12, 3), Time::midnight());
        assert_eq!(note.tasks.len(), 1, "{}", set.locale);
        assert_eq!(note.tasks[0].title, TITLE, "{}", set.locale);
        let context = note.context(0).unwrap_or_else(|| panic!("{}", set.locale));
        assert_eq!(context.items.len(), 1, "{}", set.locale);
        assert_eq!(note.outcome(0), None, "{}", set.locale);
        assert!(
            t.text.contains("Outcome:"),
            "{}: the brief names the marker",
            set.locale
        );
        assert!(note.tasks[0].token("assign").is_none(), "{}", set.locale);
    }
}

#[test]
fn r_3_1_88_every_locale_has_all_eight_named_for_their_heading() {
    // R-3.1.88: eight per locale, distinct file names (letter case ignored), portable; the file
    // name is the first heading with `:` made `-`; LF only, one final line break; de-CH never
    // uses ß (SPEC 5).
    assert_eq!(STARTER_SETS.len(), 12);
    let locales: Vec<&str> = STARTER_SETS.iter().map(|s| s.locale).collect();
    assert_eq!(
        locales,
        [
            "en-US", "en-GB", "de-DE", "de-CH", "fr-FR", "it-IT", "es-ES", "nl-NL", "sv", "da",
            "nb", "fi"
        ]
    );
    for set in &STARTER_SETS {
        let mut names: Vec<String> = set
            .templates
            .iter()
            .map(|t| t.name.to_lowercase())
            .collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), STARTER_COUNT, "{}", set.locale);
        for t in &set.templates {
            let at = format!("{} {}", set.locale, t.name);
            VaultPath::new(&format!("templates/{}", t.file_name())).unwrap();
            let heading = t
                .text
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("# "))
                .unwrap();
            assert_eq!(heading.replace(':', "-"), t.name, "{at}");
            assert!(
                !t.text.contains('\r') && t.text.ends_with('\n') && !t.text.ends_with("\n\n"),
                "{at}"
            );
            if set.locale == "de-CH" {
                assert!(!t.text.contains('ß') && !t.name.contains('ß'), "{at}");
            }
            // The format's markers and tokens stay as the format writes them.
            assert!(
                !t.text.contains("@fällig") && !t.text.contains("Kontext:"),
                "{at}"
            );
        }
    }
}

#[test]
fn r_3_1_88_each_market_has_its_own_words() {
    // R-3.1.88 (CLAUDE.md "Translations are written for the market"): the variants of one
    // language differ where their markets speak differently.
    let en_us = starter_set("en-US");
    let en_gb = starter_set("en-GB");
    assert_eq!(en_us.templates[6].name, "1-1 notes");
    assert_eq!(en_gb.templates[6].name, "One-to-one notes");
    let de = starter_set("de-DE");
    let ch = starter_set("de-CH");
    assert!(
        ch.templates[0].text.contains("## Traktanden")
            && ch.templates[0].text.contains("## Pendenzen")
    );
    assert!(de.templates[0].text.contains("## Tagesordnung"));
    // A set never repeats another language's text.
    for (i, a) in STARTER_SETS.iter().enumerate() {
        for b in &STARTER_SETS[i + 1..] {
            assert_ne!(a.templates, b.templates, "{} and {}", a.locale, b.locale);
        }
    }
}

#[test]
fn r_3_1_88_a_locale_tag_picks_its_set_as_the_app_picks_a_catalogue() {
    // R-3.1.88
    let cases = [
        ("en-US", "en-US"),
        ("en-GB", "en-GB"),
        ("en", "en-US"),
        ("en-AU", "en-US"),
        ("en_GB.UTF-8", "en-GB"),
        ("de_CH.utf8@euro", "de-CH"),
        ("de-AT", "de-DE"),
        ("de", "de-DE"),
        ("DE-ch", "de-CH"),
        ("fr", "fr-FR"),
        ("fr-CA", "fr-FR"),
        ("it_IT", "it-IT"),
        ("es-MX", "es-ES"),
        ("nl-BE", "nl-NL"),
        ("sv-SE", "sv"),
        ("sv_FI", "sv"),
        ("da-DK", "da"),
        ("nb-NO", "nb"),
        ("no", "nb"),
        ("nn_NO", "nb"),
        ("fi-FI", "fi"),
        ("ja-JP", "en-US"),
        ("C", "en-US"),
        ("POSIX", "en-US"),
        ("C.UTF-8", "en-US"),
        ("", "en-US"),
    ];
    for (tag, locale) in cases {
        assert_eq!(starter_set(tag).locale, locale, "{tag}");
    }
}

#[test]
fn r_3_3_98_a_starter_daily_note_is_known_by_its_file_name_in_any_locale() {
    // R-3.3.98, R-3.1.88
    for set in &STARTER_SETS {
        assert!(
            is_starter_daily_note(&set.daily().file_name()),
            "{}",
            set.locale
        );
        assert!(is_starter_daily_note(
            &set.daily().file_name().to_uppercase()
        ));
    }
    assert!(is_starter_daily_note("daily note.md"));
    assert!(!is_starter_daily_note("Daily note"));
    assert!(!is_starter_daily_note("Meeting notes.md"));
}

proptest! {
    /// R-3.1.88: for any day and time, every starter in every locale expands to a clean note.
    #[test]
    fn r_3_1_88_starters_are_clean_on_any_day(days in 0i32..(200 * 366), h in 0i8..24, m in 0i8..60) {
        let day = date(1900, 1, 1).checked_add(jiff::Span::new().days(days)).unwrap();
        let time = Time::new(h, m, 0, 0).unwrap();
        for set in &STARTER_SETS {
            check_clean(set, day, time);
        }
    }
}

fn vp(p: &str) -> VaultPath {
    VaultPath::new(p).unwrap()
}

#[test]
fn r_3_10_50_the_templates_folder_is_spelt_as_a_file_or_empty_folder_spells_it() {
    // R-3.10.50: a file in `Templates/` (an attachment too), or an empty `Templates/` (or a
    // folder in it), spells the folder; a file named like the folder, or a folder only starting
    // like it, does not.
    let folder = vp("templates");
    let none: [VaultPath; 0] = [];
    assert_eq!(
        templates_folder_as_spelt(&folder, &[vp("Templates/logo.png")], &none),
        vp("Templates")
    );
    assert_eq!(
        templates_folder_as_spelt(&folder, &none, &[vp("TEMPLATES")]),
        vp("TEMPLATES")
    );
    assert_eq!(
        templates_folder_as_spelt(&folder, &none, &[vp("Templates/work")]),
        vp("Templates")
    );
    assert_eq!(
        templates_folder_as_spelt(&folder, &[vp("Templates"), vp("Templatesx/a.md")], &none),
        folder
    );
    assert_eq!(
        templates_folder_as_spelt(&vp("a/Vorlagen"), &[vp("A/vorlagen/x.md")], &none),
        vp("A/vorlagen")
    );
}

#[test]
fn r_3_1_88_missing_starters_skips_names_a_template_has_at_any_depth() {
    // R-3.1.88: a starter is there when a template at any depth has its file name, letter case
    // ignored.
    let set = starter_set("en-US");
    let all = starter_paths(set, &vp("Templates")).unwrap();
    assert_eq!(all.len(), STARTER_COUNT);
    assert!(all.iter().all(|(p, _)| p.parent() == Some(vp("Templates"))));
    let missing = missing_starters(&all, &[vp("templates/work/DAILY NOTE.md")]);
    assert_eq!(missing.len(), STARTER_COUNT - 1);
    assert!(
        missing
            .iter()
            .all(|(p, _)| p.file_name() != "Daily note.md")
    );
}

/// Paths matching `pattern` that are vault paths. Three letters can spell a name Windows reserves
/// (`nUL`, `con`, `Aux`), which no vault path is (docs/spec/01-vault-format.md, portable paths);
/// the test once failed on `nUL`.
fn portable(pattern: &'static str) -> impl Strategy<Value = String> {
    pattern.prop_filter("a portable vault path", |p| VaultPath::new(p).is_ok())
}

proptest! {
    /// R-3.10.50: whatever the vault holds, the folder chosen differs from the configured one at
    /// most in letter case, and is the configured one when nothing spells it otherwise.
    #[test]
    fn r_3_10_50_the_spelt_folder_differs_only_in_case(
        files in proptest::collection::vec(portable("[a-zA-Z]{1,3}(/[a-zA-Z]{1,3}){0,2}"), 0..6),
        folders in proptest::collection::vec(portable("[a-zA-Z]{1,3}(/[a-zA-Z]{1,3}){0,1}"), 0..4),
        configured in portable("[a-zA-Z]{1,3}"),
    ) {
        let folder = vp(&configured);
        let files: Vec<VaultPath> = files.iter().map(|f| vp(f)).collect();
        let folders: Vec<VaultPath> = folders.iter().map(|f| vp(f)).collect();
        let spelt = templates_folder_as_spelt(&folder, &files, &folders);
        prop_assert_eq!(spelt.case_key(), folder.case_key());
        let key = folder.case_key();
        let respelt = files.iter().any(|f| f.segments().count() > 1 && f.segments().next().is_some_and(|s| s.to_lowercase() == key))
            || folders.iter().any(|f| f.segments().next().is_some_and(|s| s.to_lowercase() == key));
        if !respelt {
            prop_assert_eq!(spelt, folder);
        }
    }
}
