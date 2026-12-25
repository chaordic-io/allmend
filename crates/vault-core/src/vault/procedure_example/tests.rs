// SPDX-License-Identifier: AGPL-3.0-or-later
//! The example procedure (R-3.1.90): in every locale and for any title, a clean, runnable
//! procedure of the format; written per market; chosen by locale tag as the starter templates
//! are; its line of prose naming the app's own "Start procedure…" in that language.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use proptest::prelude::*;

use super::{PROCEDURE_EXAMPLES, procedure_example, procedure_example_for};
use crate::format::ParsedNote;
use crate::format::procedure::Procedure;
use crate::format::template::is_variable;
use crate::lint::lint;
use crate::ops::NoteSet;
use crate::paths::VaultPath;
use crate::vault::starter::STARTER_SETS;

/// The example for `locale` titled `title`, parsed at `procedures/Example.md`.
fn parsed(locale: &str, title: &str) -> ParsedNote {
    let path = VaultPath::new("procedures/Example.md").unwrap();
    ParsedNote::parse(path, procedure_example(locale, title))
}

/// R-3.1.90: the note parses, writes back unchanged, is a procedure with an input (no template
/// variable), a decision with an option naming an existing section and one naming none, a
/// section, relative dates in its steps, and lints with no diagnostic at all.
fn check_runnable(locale: &str, title: &str) {
    let note = parsed(locale, title);
    let at = format!("{locale} {title:?}");
    assert_eq!(note.apply(&[]).unwrap(), note.source(), "{at}: round trip");
    let p = Procedure::read(&note).unwrap_or_else(|| panic!("{at}: no procedure"));
    // The title as R-3.1.7 reads `# <title>` (inline markup removed: `&Gt;` reads as `≫`), the
    // same as a note `create_note` titles so (R-3.10.15); the typed text for a title with none.
    let heading = ParsedNote::parse(VaultPath::new("Title.md").unwrap(), format!("# {title}\n"));
    assert_eq!(p.title, heading.title, "{at}");
    assert!(!p.inputs.is_empty() && !p.inputs_invalid, "{at}: inputs");
    assert!(
        p.inputs.iter().all(|i| !is_variable(i)),
        "{at}: an input is a variable"
    );
    assert!(!p.sections.is_empty(), "{at}: no section");
    let decision = p
        .decisions
        .first()
        .unwrap_or_else(|| panic!("{at}: no decision"));
    assert!(
        decision
            .options
            .iter()
            .any(|o| o.section.as_ref().is_some_and(|s| p.section(s).is_some())),
        "{at}: no option branches"
    );
    assert!(
        decision.options.iter().any(|o| o.section.is_none()),
        "{at}: no option only records the choice"
    );
    // A step after the decision, so a run shows the join (R-3.1.78).
    assert!(
        p.main.last().is_some_and(|&last| last > decision.task),
        "{at}: no step after the decision"
    );
    let relative = note
        .tasks
        .iter()
        .filter_map(|t| t.token("due").and_then(|d| d.value.clone()))
        .filter(|d| d.starts_with('+'))
        .count();
    assert!(relative >= 2, "{at}: relative dates");
    // Every input is used in a step, and every step's `{{…}}` is an input.
    for input in &p.inputs {
        assert!(
            note.source().contains(&format!("{{{{{input}}}}}")),
            "{at}: {input} unused"
        );
    }
    let notes = [note.clone()];
    let found = lint(
        &NoteSet::new(&notes, VaultPath::new("Inbox.md").unwrap()),
        &[],
    );
    assert_eq!(found, Vec::new(), "{at}: lint");
}

#[test]
fn r_3_1_90_every_locales_example_is_a_clean_runnable_procedure() {
    // R-3.1.90, R-3.1.77, R-3.1.80
    for e in &PROCEDURE_EXAMPLES {
        check_runnable(e.locale, "Client onboarding");
    }
}

#[test]
fn r_3_1_90_a_title_with_an_entity_is_read_as_its_heading_reads() {
    // R-3.1.90, R-3.1.7: the property's shrunk failure (`a&Gt;` reads as `a≫`), kept as a case.
    for e in &PROCEDURE_EXAMPLES {
        check_runnable(e.locale, "a&Gt;");
        check_runnable(e.locale, "Tom &amp; Jerry");
    }
    assert_eq!(parsed("en-US", "a&Gt;").title, "a\u{226b}");
}

proptest! {
    #[test]
    fn r_3_1_90_the_example_is_clean_for_any_title(
        at in 0..PROCEDURE_EXAMPLES.len(),
        // A title as typed: letters, digits, spaces and the punctuation names carry.
        title in "[A-Za-zÀ-ÿ0-9][A-Za-zÀ-ÿ0-9 .,:;!?'’()&+/-]{0,40}",
    ) {
        // R-3.1.90 (a property over the twelve locales and any title).
        prop_assume!(!title.trim().is_empty());
        check_runnable(PROCEDURE_EXAMPLES[at].locale, title.trim());
    }
}

#[test]
fn r_3_1_90_the_title_goes_between_the_frontmatter_and_the_body() {
    // R-3.1.90: the file's frontmatter, `# <title>`, a blank line, the file's body.
    let text = procedure_example("en-US", "Hand-over");
    assert!(
        text.starts_with("---\ntype: procedure\ninputs: [client]\n---\n# Hand-over\n\nAn example"),
        "{text}"
    );
    assert!(text.ends_with("- [ ] Draft the contract for {{client}} @due(+3d)\n"));
}

#[test]
fn r_3_1_90_every_locale_has_one_written_in_the_formats_terms() {
    // R-3.1.90: one per launch locale, in the starter sets' order; frontmatter first, then the
    // prose line; LF only, one final line break; the format's tokens and arrow as the format
    // writes them; de-CH never uses ß (SPEC 5).
    let locales: Vec<&str> = PROCEDURE_EXAMPLES.iter().map(|e| e.locale).collect();
    let starters: Vec<&str> = STARTER_SETS.iter().map(|s| s.locale).collect();
    assert_eq!(locales, starters);
    for e in &PROCEDURE_EXAMPLES {
        let at = e.locale;
        assert!(
            e.text.starts_with("---\ntype: procedure\ninputs: ["),
            "{at}"
        );
        assert!(
            !e.text.contains('\r') && e.text.ends_with('\n') && !e.text.ends_with("\n\n"),
            "{at}"
        );
        assert!(!e.text.contains("\n# "), "{at}: the title is the core's");
        assert!(
            e.text.contains(" → [[#") && e.text.contains("@due(+"),
            "{at}"
        );
        if at == "de-CH" {
            assert!(!e.text.contains('ß'), "{at}");
        }
        // The prose line is the body's first line, and no step (R-3.1.81: runs never copy it).
        let body = e.text.split("\n---\n").nth(1).unwrap();
        let first = body.lines().next().unwrap();
        assert!(!first.starts_with("- ") && !first.is_empty(), "{at}");
    }
    // A locale never repeats another's text; the English variants differ where their markets do.
    for (i, a) in PROCEDURE_EXAMPLES.iter().enumerate() {
        for b in &PROCEDURE_EXAMPLES[i + 1..] {
            assert_ne!(a.text, b.text, "{} and {}", a.locale, b.locale);
        }
    }
}

/// The app's catalogue for `locale` (`app/src/i18n/locales/<locale>.json`).
fn catalogue(locale: &str) -> serde_json::Value {
    let text = match locale {
        "en-US" => include_str!("../../../../../app/src/i18n/locales/en-US.json"),
        "en-GB" => include_str!("../../../../../app/src/i18n/locales/en-GB.json"),
        "de-DE" => include_str!("../../../../../app/src/i18n/locales/de-DE.json"),
        "de-CH" => include_str!("../../../../../app/src/i18n/locales/de-CH.json"),
        "fr-FR" => include_str!("../../../../../app/src/i18n/locales/fr-FR.json"),
        "it-IT" => include_str!("../../../../../app/src/i18n/locales/it-IT.json"),
        "es-ES" => include_str!("../../../../../app/src/i18n/locales/es-ES.json"),
        "nl-NL" => include_str!("../../../../../app/src/i18n/locales/nl-NL.json"),
        "sv" => include_str!("../../../../../app/src/i18n/locales/sv.json"),
        "da" => include_str!("../../../../../app/src/i18n/locales/da.json"),
        "nb" => include_str!("../../../../../app/src/i18n/locales/nb.json"),
        "fi" => include_str!("../../../../../app/src/i18n/locales/fi.json"),
        other => panic!("no catalogue {other}"),
    };
    serde_json::from_str(text).unwrap()
}

#[test]
fn r_3_1_90_the_prose_names_the_apps_start_procedure_in_its_language() {
    // R-3.1.90, CLAUDE.md "Claims match the code": the line says to try the example with the
    // note's "…" menu item, by the name the app gives it in the same language.
    for e in &PROCEDURE_EXAMPLES {
        let label = catalogue(e.locale)["procedure.start"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(e.text.contains(&label), "{}: {label}", e.locale);
    }
}

#[test]
fn r_3_1_90_a_locale_tag_picks_its_example_as_it_picks_a_starter_set() {
    // R-3.1.90, R-3.1.88: the starters' resolution, so a tag gets the same language in both.
    for tag in [
        "en-US",
        "en-GB",
        "en",
        "en_GB.UTF-8",
        "de_CH.utf8@euro",
        "de-AT",
        "DE-ch",
        "fr-CA",
        "it_IT",
        "es-MX",
        "nl-BE",
        "sv_FI",
        "da-DK",
        "no",
        "nn_NO",
        "fi-FI",
        "ja-JP",
        "C",
        "POSIX",
        "",
    ] {
        assert_eq!(
            procedure_example_for(tag).locale,
            crate::vault::starter::starter_set(tag).locale,
            "{tag}"
        );
    }
    assert_eq!(procedure_example_for("de-AT").locale, "de-DE");
    assert_eq!(procedure_example_for("C").locale, "en-US");
}
