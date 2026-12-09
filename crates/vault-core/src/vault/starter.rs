// SPDX-License-Identifier: AGPL-3.0-or-later
//! The starter templates (R-3.1.88; docs/proposals/starter-templates.md): eight template notes in
//! each of the twelve launch locales, written for each market. The texts are data, one Markdown
//! file per template and locale under `starter/<locale>/`, so a locale is a row here and never a
//! branch (E4). Which set a locale tag gets follows the app's catalogue choice
//! (`app/src/i18n/locales.ts`): the same language and region, else the language's first set.

use std::collections::BTreeSet;

use crate::paths::{PathError, VaultPath};

/// How many starter templates each locale has.
pub const STARTER_COUNT: usize = 8;

/// Where the Daily note is in each set's [`StarterSet::templates`] (R-3.3.98).
const DAILY: usize = 1;

/// One starter template: its file name without `.md` and its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarterTemplate {
    /// The file name without `.md`: the template's name in its language, made portable.
    pub name: &'static str,
    /// The note's text, LF line endings.
    pub text: &'static str,
}

impl StarterTemplate {
    /// The file name the template is written as (`Meeting notes.md`).
    #[must_use]
    pub fn file_name(&self) -> String {
        format!("{}.md", self.name)
    }
}

/// One locale's starter templates, always in the same order: Meeting notes, Daily note, Project
/// brief, Agent task brief, Decision record, Weekly review, 1:1 notes, Research note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarterSet {
    /// The locale, as the app names its catalogue (`en-US`, `fr-FR`, `sv`).
    pub locale: &'static str,
    /// The eight templates.
    pub templates: [StarterTemplate; STARTER_COUNT],
}

impl StarterSet {
    /// The set's Daily note (R-3.3.98).
    #[must_use]
    pub fn daily(&self) -> &StarterTemplate {
        &self.templates[DAILY]
    }
}

/// A set from its locale and its eight file names, the texts read from `starter/<locale>/`.
macro_rules! set {
    ($locale:literal, [$($name:literal),* $(,)?]) => {
        StarterSet {
            locale: $locale,
            templates: [$(StarterTemplate {
                name: $name,
                text: include_str!(concat!("starter/", $locale, "/", $name, ".md")),
            }),*],
        }
    };
}

/// Every locale's set, in the app's order of locales; en-US, the first, is the fallback.
pub static STARTER_SETS: [StarterSet; 12] = [
    set!(
        "en-US",
        [
            "Meeting notes",
            "Daily note",
            "Project brief",
            "Agent task brief",
            "Decision record",
            "Weekly review",
            "1-1 notes",
            "Research note"
        ]
    ),
    set!(
        "en-GB",
        [
            "Meeting notes",
            "Daily note",
            "Project brief",
            "Agent task brief",
            "Decision record",
            "Weekly review",
            "One-to-one notes",
            "Research note"
        ]
    ),
    set!(
        "de-DE",
        [
            "Besprechungsnotizen",
            "Tagesnotiz",
            "Projektsteckbrief",
            "Agentenauftrag",
            "Entscheidungsprotokoll",
            "Wochenrückblick",
            "Einzelgespräch",
            "Recherchenotiz"
        ]
    ),
    set!(
        "de-CH",
        [
            "Sitzungsnotizen",
            "Tagesnotiz",
            "Projektsteckbrief",
            "Agentenauftrag",
            "Entscheidungsprotokoll",
            "Wochenrückblick",
            "Einzelgespräch",
            "Recherchenotiz"
        ]
    ),
    set!(
        "fr-FR",
        [
            "Compte rendu de réunion",
            "Note du jour",
            "Fiche projet",
            "Mission pour un agent",
            "Fiche de décision",
            "Bilan de la semaine",
            "Point individuel",
            "Note de recherche"
        ]
    ),
    set!(
        "it-IT",
        [
            "Verbale di riunione",
            "Nota del giorno",
            "Scheda progetto",
            "Incarico per un agente",
            "Scheda decisione",
            "Revisione settimanale",
            "Colloquio individuale",
            "Nota di ricerca"
        ]
    ),
    set!(
        "es-ES",
        [
            "Acta de reunión",
            "Nota del día",
            "Ficha de proyecto",
            "Encargo para un agente",
            "Registro de decisión",
            "Repaso semanal",
            "Reunión individual",
            "Nota de investigación"
        ]
    ),
    set!(
        "nl-NL",
        [
            "Vergadernotities",
            "Dagnotitie",
            "Projectplan",
            "Opdracht voor een agent",
            "Besluitverslag",
            "Weekterugblik",
            "1-op-1-gesprek",
            "Onderzoeksnotitie"
        ]
    ),
    set!(
        "sv",
        [
            "Mötesanteckningar",
            "Dagsanteckning",
            "Projektbeskrivning",
            "Uppdrag till en agent",
            "Beslutsprotokoll",
            "Veckogenomgång",
            "Enskilt samtal",
            "Researchanteckning"
        ]
    ),
    set!(
        "da",
        [
            "Mødereferat",
            "Dagsnote",
            "Projektbeskrivelse",
            "Opgave til en agent",
            "Beslutningsnotat",
            "Ugegennemgang",
            "1-1-samtale",
            "Researchnote"
        ]
    ),
    set!(
        "nb",
        [
            "Møtereferat",
            "Dagsnotat",
            "Prosjektbeskrivelse",
            "Oppdrag til en agent",
            "Beslutningsnotat",
            "Ukegjennomgang",
            "1-1-samtale",
            "Researchnotat"
        ]
    ),
    set!(
        "fi",
        [
            "Kokousmuistio",
            "Päivämuistio",
            "Projektikuvaus",
            "Toimeksianto agentille",
            "Päätösmuistio",
            "Viikkokatsaus",
            "Kahdenkeskinen keskustelu",
            "Selvitysmuistio"
        ]
    ),
];

/// Languages served by another language's set: Norwegian (`no`) and Nynorsk read Bokmål, as in
/// the app's catalogues.
const LANGUAGE_ALIASES: [(&str, &str); 2] = [("no", "nb"), ("nn", "nb")];

/// A locale tag's language (lower case) and region (upper case, when it has one): `de-CH`,
/// `de_CH.UTF-8` and `de_CH@euro` all give `("de", Some("CH"))`.
fn language_and_region(tag: &str) -> (String, Option<String>) {
    let tag = tag.split(['.', '@']).next().unwrap_or_default();
    let mut parts = tag.split(['-', '_']).filter(|p| !p.is_empty());
    let language = parts.next().unwrap_or_default().to_ascii_lowercase();
    let language = LANGUAGE_ALIASES
        .iter()
        .find(|(from, _)| *from == language)
        .map_or(language, |(_, to)| (*to).to_owned());
    // The region is the first later part of two letters or three digits (`zh-Hant-TW`).
    let region = parts
        .find(|p| {
            (p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic()))
                || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
        })
        .map(str::to_ascii_uppercase);
    (language, region)
}

/// The starter set for a locale tag (R-3.1.88): the set of the same language and region, else
/// that language's first, else en-US (also for `C`, `POSIX` and an empty tag).
#[must_use]
pub fn starter_set(tag: &str) -> &'static StarterSet {
    &STARTER_SETS[locale_row(tag, &STARTER_SETS.map(|s| s.locale))]
}

/// Which of `locales` (the app's locale names, en-US first) a locale tag picks, as the app picks
/// a catalogue (R-3.1.88): the same language and region, else that language's first, else the
/// first (also for `C`, `POSIX` and an empty tag). Shared by every text kept per locale as data
/// (the starter templates, the example procedure, R-3.1.90), so a locale is a row, never a branch
/// (E4).
pub(crate) fn locale_row(tag: &str, locales: &[&str]) -> usize {
    let (language, region) = language_and_region(tag);
    let same_language = || {
        locales
            .iter()
            .enumerate()
            .filter(|(_, l)| language_and_region(l).0 == language)
    };
    same_language()
        .find(|(_, l)| language_and_region(l).1 == region)
        .or_else(|| same_language().next())
        .map_or(0, |(i, _)| i)
}

/// Whether `file_name` (`Daily note.md`) is a starter Daily note's in any locale, letter case
/// ignored (R-3.3.98).
#[must_use]
pub fn is_starter_daily_note(file_name: &str) -> bool {
    let wanted = file_name.to_lowercase();
    STARTER_SETS
        .iter()
        .any(|s| s.daily().file_name().to_lowercase() == wanted)
}

/// The templates folder `folder` (R-3.1.75) as the vault spells it (R-3.10.50): when one of the
/// `files` is in a folder that differs from it only in letter case (`Templates/a.png` for
/// `templates`), or one of the empty `folders` is that folder or lies in it, that spelling;
/// else `folder` as given. Writing there never makes a second folder beside the existing one
/// (R-3.1.3), and on storage that folds case the path written is the path the disk has
/// (R-3.10.16).
#[must_use]
pub fn templates_folder_as_spelt<'a>(
    folder: &VaultPath,
    files: impl IntoIterator<Item = &'a VaultPath>,
    folders: impl IntoIterator<Item = &'a VaultPath>,
) -> VaultPath {
    let depth = folder.segments().count();
    let key = folder.case_key();
    let spelt = |p: &VaultPath, min: usize| {
        let segments: Vec<&str> = p.segments().collect();
        (segments.len() >= min)
            .then(|| VaultPath::new(&segments[..depth].join("/")).ok())
            .flatten()
            .filter(|s| s.case_key() == key)
    };
    files
        .into_iter()
        .find_map(|p| spelt(p, depth + 1))
        .or_else(|| folders.into_iter().find_map(|p| spelt(p, depth)))
        .unwrap_or_else(|| folder.clone())
}

/// Each starter of `set` with the path it is written at in `folder` (R-3.1.88).
///
/// # Errors
/// A starter name that cannot be joined onto `folder`.
pub fn starter_paths(
    set: &StarterSet,
    folder: &VaultPath,
) -> Result<Vec<(VaultPath, &'static str)>, PathError> {
    set.templates
        .iter()
        .map(|t| Ok((folder.join(&t.file_name())?, t.text)))
        .collect()
}

/// The `starters` ([`starter_paths`]) the vault lacks (R-3.1.88, R-3.10.50): a starter is there
/// when one of the `templates` (the template notes, at any depth) has its file name, letter case
/// ignored.
#[must_use]
pub fn missing_starters<'a>(
    starters: &[(VaultPath, &'static str)],
    templates: impl IntoIterator<Item = &'a VaultPath>,
) -> Vec<(VaultPath, &'static str)> {
    let have: BTreeSet<String> = templates
        .into_iter()
        .map(|p| p.file_name().to_lowercase())
        .collect();
    starters
        .iter()
        .filter(|(path, _)| !have.contains(&path.file_name().to_lowercase()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests;
