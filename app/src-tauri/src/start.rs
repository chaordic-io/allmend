// SPDX-License-Identifier: AGPL-3.0-or-later
//! When the app can't start (R-3.6.139; docs/proposals/starts-everywhere.md §3.5).
//!
//! The shell creates the main window itself ([`create_main_window`]; `tauri.conf.json` marks it
//! `create: false`) rather than letting Tauri do it, because Tauri panics on a window that fails
//! during its own setup. If the window or its web view can't be created, the shell says so in a
//! native message box ([`NativeNotice`], rfd: GTK, `AppKit` or the Win32 message box), as there is no
//! page to say it in: one sentence of cause in the user's language (the system's preferred
//! languages, [`resolve_locale`], as the UI picks its own when its language setting is "System"),
//! the help page's address, and a button that opens it. The failure is reported as one error line
//! in the shell's log, the desktop's error-report path (R-3.6.35). The messages are the
//! `startFailure.*` keys of the UI's catalogues, copied into the shell by `build.rs`.
//!
//! A missing system library that stops the program before it runs can't be caught here; packaging
//! and the start checks (`make bundle-smoke`, release.yml) cover that.

use std::path::Path;

use tauri::{AppHandle, Runtime};

include!(concat!(env!("OUT_DIR"), "/start_failure_messages.rs"));

/// The help page "If Allmend doesn't start" (R-3.6.140), in the repository.
pub const HELP_URL: &str =
    "https://github.com/chaordic-io/allmend/blob/main/docs/help/if-allmend-doesnt-start.md";

/// The label of the window the shell creates at start.
pub const MAIN_WINDOW: &str = "main";

/// The environment variable that makes a debug build fail to create its window, for the test of
/// this path (`tests/start_failure.rs`). Release builds never read it.
pub const FORCE_FAILURE_VAR: &str = "ALLMEND_DEBUG_FAIL_START";

/// The launch locales in the UI's order (`app/src/i18n/locales.ts` `LOCALES`, pinned by a test):
/// a language without a matching region takes the first one listed (en → en-US, de → de-DE).
pub const LOCALES: [&str; 12] = [
    "en-US", "en-GB", "de-DE", "de-CH", "fr-FR", "it-IT", "es-ES", "nl-NL", "sv", "da", "nb", "fi",
];

/// The catalogue whose messages are the source, and the fallback.
pub const SOURCE_LOCALE: &str = "en-US";

/// Languages read in another language's catalogue: Norwegian (`no`) and Nynorsk read Bokmål, as
/// in the UI (`LANGUAGE_ALIASES` in `app/src/i18n/locales.ts`).
const LANGUAGE_ALIASES: [(&str, &str); 2] = [("no", "nb"), ("nn", "nb")];

/// Why the app couldn't start, as the message names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The window, or the system's web view in it, couldn't be created.
    Window,
    /// Anything else that stopped the start.
    Other,
}

impl Cause {
    /// The cause of `error`.
    #[must_use]
    pub fn of(error: &tauri::Error) -> Self {
        match error {
            tauri::Error::Runtime(
                tauri_runtime::Error::CreateWebview(_) | tauri_runtime::Error::CreateWindow,
            )
            | tauri::Error::WebviewNotFound
            | tauri::Error::WindowNotFound => Self::Window,
            _ => Self::Other,
        }
    }

    /// Its name in the log.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Other => "other",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Window => "startFailure.window",
            Self::Other => "startFailure.other",
        }
    }
}

/// The message box's text in one locale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The catalogue it comes from.
    pub locale: &'static str,
    /// The box's title.
    pub title: String,
    /// The cause in one sentence, then where the help page is.
    pub text: String,
    /// The button that opens the help page.
    pub open_help: String,
    /// The button that closes the box.
    pub close: String,
}

/// The message in `locale`'s catalogue (the source's for an unknown locale).
#[must_use]
pub fn message(locale: &str, cause: Cause) -> Message {
    let catalogue = CATALOGUES
        .iter()
        .find(|(l, _)| *l == locale)
        .or_else(|| CATALOGUES.iter().find(|(l, _)| *l == SOURCE_LOCALE));
    let locale = catalogue.map_or(SOURCE_LOCALE, |(l, _)| l);
    let text = |key: &str| -> String {
        catalogue
            .and_then(|(_, messages)| messages.iter().find(|(k, _)| *k == key))
            .map_or_else(|| key.to_owned(), |(_, m)| (*m).to_owned())
    };
    Message {
        locale,
        title: text("startFailure.title"),
        text: format!(
            "{}\n\n{}",
            text(cause.key()),
            text("startFailure.help").replace("{url}", HELP_URL)
        ),
        open_help: text("startFailure.openHelp"),
        close: text("startFailure.close"),
    }
}

/// A language tag's language and region, lower- and upper-cased: BCP 47 (`de-CH`) or POSIX
/// (`de_CH.UTF-8@euro`); `None` for `C`, `POSIX` or anything that isn't a tag.
fn language_and_region(tag: &str) -> Option<(String, Option<String>)> {
    let tag = tag.split(['.', '@']).next().unwrap_or_default();
    let mut parts = tag.split(['-', '_']);
    let language = parts.next()?.to_ascii_lowercase();
    if !(2..=3).contains(&language.len()) || !language.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    // A script subtag (four letters, `zh-Hant-TW`) may come before the region.
    let region = parts
        .find(|p| p.len() != 4)
        .filter(|p| {
            (p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic()))
                || (p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_ascii_uppercase);
    Some((language, region))
}

fn language_of(locale: &str) -> (&str, Option<&str>) {
    let mut parts = locale.splitn(2, '-');
    (parts.next().unwrap_or_default(), parts.next())
}

/// The launch locale for the preferred languages, in order: the first one there is a catalogue
/// for, by region, then by language; otherwise the source locale (the UI's `resolveLocale`).
#[must_use]
pub fn resolve_locale<I, S>(preferred: I) -> &'static str
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    for tag in preferred {
        let Some((language, region)) = language_and_region(tag.as_ref()) else {
            continue;
        };
        let language = LANGUAGE_ALIASES
            .iter()
            .find(|(from, _)| *from == language)
            .map_or(language.as_str(), |(_, to)| to);
        let mut candidates = LOCALES.iter().filter(|l| language_of(l).0 == language);
        let first = candidates.clone().next();
        if let Some(same) = candidates.find(|l| language_of(l).1 == region.as_deref()) {
            return same;
        }
        if let Some(first) = first {
            return first;
        }
    }
    SOURCE_LOCALE
}

/// The launch locale for the system's preferred languages.
#[must_use]
pub fn system_locale() -> &'static str {
    resolve_locale(sys_locale::get_locales())
}

/// Shows the message and answers whether the person asked for the help page.
pub trait Notice {
    /// Shows `message` until it is answered; true when "open the help page" was chosen.
    fn show(&self, message: &Message) -> bool;
}

/// The system's own message box.
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeNotice;

impl Notice for NativeNotice {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn show(&self, message: &Message) -> bool {
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(&message.title)
            .set_description(&message.text)
            .set_buttons(rfd::MessageButtons::OkCancelCustom(
                message.open_help.clone(),
                message.close.clone(),
            ))
            .show();
        answer == rfd::MessageDialogResult::Custom(message.open_help.clone())
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn show(&self, _message: &Message) -> bool {
        false // the mobile shells come in phase 3
    }
}

/// Reports a start that failed with `error`: one error line in the shell's log (R-3.6.35), then
/// the message in `locale`, and the help page opened with `opener` when asked for. Returns the
/// cause.
pub fn report(
    error: &tauri::Error,
    locale: &'static str,
    notice: &dyn Notice,
    opener: &crate::attach::FileOpener,
) -> Cause {
    let cause = Cause::of(error);
    tracing::error!(
        cause = cause.name(),
        locale,
        "the app could not start: {error}"
    );
    if notice.show(&message(locale, cause))
        && let Err(open) = opener.open(Path::new(HELP_URL))
    {
        // The address is in the message, to be opened by hand.
        tracing::warn!("could not open the help page: {open}");
    }
    cause
}

/// The failure a debug build fakes when [`FORCE_FAILURE_VAR`] is set: the web view could not be
/// created, as on Windows without `WebView2`.
#[must_use]
pub fn forced_failure() -> tauri::Error {
    tauri::Error::Runtime(tauri_runtime::Error::CreateWebview(Box::new(
        std::io::Error::other(format!("forced by {FORCE_FAILURE_VAR}")),
    )))
}

/// Creates the main window from its configuration (`tauri.conf.json`, label [`MAIN_WINDOW`]).
/// A debug build with [`FORCE_FAILURE_VAR`] set fails here instead, with [`forced_failure`].
///
/// # Errors
/// When the window or its web view can't be created.
pub fn create_main_window<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if cfg!(debug_assertions) && std::env::var_os(FORCE_FAILURE_VAR).is_some() {
        return Err(forced_failure());
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW)
        .ok_or(tauri::Error::WindowNotFound)?
        .clone();
    tauri::WebviewWindowBuilder::from_config(app, &config)?.build()?;
    Ok(())
}

/// Reports `error` ([`report`], in the system's language, with the native message box) off the
/// main thread, which keeps running the event loop the message box needs, then ends the app with
/// exit code 1.
pub fn fail<R: Runtime>(app: &AppHandle<R>, error: tauri::Error) {
    let handle = app.clone();
    std::thread::spawn(move || {
        report(
            &error,
            system_locale(),
            &NativeNotice,
            &crate::attach::FileOpener::default(),
        );
        handle.exit(1);
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::logged;

    const LOCALES_TS: &str = include_str!("../../src/i18n/locales.ts");

    fn catalogue(locale: &str) -> BTreeMap<String, String> {
        let path = format!(
            "{}/../src/i18n/locales/{locale}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn r_3_6_139_the_locales_are_the_uis_in_its_order() {
        let list = LOCALES_TS
            .split("export const LOCALES = [")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .unwrap();
        let ts: Vec<&str> = list
            .split(',')
            .map(|s| s.trim().trim_matches('"'))
            .filter(|s| !s.is_empty())
            .collect();
        assert_eq!(ts, LOCALES);
        assert!(LOCALES_TS.contains(&format!("SOURCE_LOCALE = \"{SOURCE_LOCALE}\"")));
        assert!(LOCALES_TS.contains(r#"{ no: "nb", nn: "nb" }"#));
    }

    #[test]
    fn r_3_6_139_every_catalogue_has_the_messages_and_the_shell_carries_them() {
        let generated: BTreeSet<&str> = CATALOGUES.iter().map(|(l, _)| *l).collect();
        assert_eq!(generated, LOCALES.into_iter().collect::<BTreeSet<_>>());
        for (locale, messages) in CATALOGUES {
            let source = catalogue(locale);
            let keys: Vec<&str> = messages.iter().map(|(k, _)| *k).collect();
            assert_eq!(
                keys,
                [
                    "startFailure.close",
                    "startFailure.help",
                    "startFailure.openHelp",
                    "startFailure.other",
                    "startFailure.title",
                    "startFailure.window",
                ],
                "{locale}"
            );
            for (key, text) in *messages {
                assert_eq!(
                    source.get(*key).map(String::as_str),
                    Some(*text),
                    "{locale}"
                );
            }
        }
    }

    #[test]
    fn r_3_6_139_the_message_names_the_cause_and_the_help_page_in_the_locale() {
        let english = message("en-US", Cause::Window);
        let en = catalogue("en-US");
        assert_eq!(english.title, en["startFailure.title"]);
        assert!(english.text.starts_with(&en["startFailure.window"]));
        assert!(english.text.ends_with(HELP_URL), "{}", english.text);
        assert!(!english.text.contains("{url}"));
        assert_eq!(english.open_help, en["startFailure.openHelp"]);
        assert_eq!(english.close, en["startFailure.close"]);
        assert!(
            message("en-US", Cause::Other)
                .text
                .starts_with(&en["startFailure.other"])
        );
        for locale in LOCALES {
            let m = message(locale, Cause::Window);
            assert_eq!(m.locale, locale);
            assert_eq!(m.title, catalogue(locale)["startFailure.title"]);
            assert!(m.text.contains(HELP_URL), "{locale}: {}", m.text);
        }
        let swiss = message("de-CH", Cause::Window);
        assert!(!format!("{swiss:?}").contains('ß'));
        assert_eq!(message("xx-YY", Cause::Window).locale, SOURCE_LOCALE);
    }

    #[test]
    fn r_3_6_139_the_locale_follows_the_systems_languages_as_the_ui_does() {
        // The cases of the UI's own test (app/src/i18n/locales.test.ts).
        for locale in LOCALES {
            assert_eq!(resolve_locale([locale]), locale);
            assert_eq!(resolve_locale([locale.to_lowercase()]), locale);
        }
        let cases: [(&[&str], &str); 16] = [
            (&["de-CH"], "de-CH"),
            (&["de-AT"], "de-DE"),
            (&["de"], "de-DE"),
            (&["en"], "en-US"),
            (&["en-AU"], "en-US"),
            (&["fr-CA"], "fr-FR"),
            (&["fr-CH"], "fr-FR"),
            (&["sv-FI"], "sv"),
            (&["fi-FI"], "fi"),
            (&["no"], "nb"),
            (&["nn-NO"], "nb"),
            (&["nb-NO"], "nb"),
            (&["ja-JP", "da-DK", "de-DE"], "da"),
            (&["ja-JP", "zh"], SOURCE_LOCALE),
            (&[], SOURCE_LOCALE),
            (&["not a tag", "it"], "it-IT"),
        ];
        for (preferred, expected) in cases {
            assert_eq!(resolve_locale(preferred), expected, "{preferred:?}");
        }
        // What Linux and macOS hand over besides BCP 47 tags.
        assert_eq!(resolve_locale(["de_CH.UTF-8"]), "de-CH");
        assert_eq!(resolve_locale(["en_GB.UTF-8@euro"]), "en-GB");
        assert_eq!(resolve_locale(["C", "POSIX", "fr_BE"]), "fr-FR");
        assert_eq!(resolve_locale(["zh-Hant-TW", "nl-Latn-BE"]), "nl-NL");
        assert_eq!(resolve_locale(["es-419"]), "es-ES");
    }

    #[test]
    fn r_3_6_139_a_window_or_web_view_failure_is_named_as_such() {
        assert_eq!(Cause::of(&forced_failure()), Cause::Window);
        assert_eq!(
            Cause::of(&tauri::Error::Runtime(tauri_runtime::Error::CreateWindow)),
            Cause::Window
        );
        assert_eq!(Cause::of(&tauri::Error::WindowNotFound), Cause::Window);
        assert_eq!(
            Cause::of(&tauri::Error::AssetNotFound("index.html".into())),
            Cause::Other
        );
        assert_eq!(Cause::Window.name(), "window");
        assert_eq!(Cause::Other.name(), "other");
    }

    /// Records what it was shown and answers as told.
    struct Answer {
        open_help: bool,
        shown: Mutex<Vec<Message>>,
    }

    impl Notice for Answer {
        fn show(&self, message: &Message) -> bool {
            self.shown.lock().unwrap().push(message.clone());
            self.open_help
        }
    }

    /// A file opener that records what it is asked to open, and the record.
    fn recording_opener() -> (crate::attach::FileOpener, Arc<Mutex<Vec<String>>>) {
        let record = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&record);
        let recording = crate::attach::FileOpener::default();
        recording.replace(move |path| {
            into.lock().unwrap().push(path.display().to_string());
            Ok(())
        });
        (recording, record)
    }

    // E9: the failure is one error line, with the cause and the locale; the message is shown once
    // and the help page opens only when asked for.
    #[test]
    fn r_3_6_139_a_failed_start_is_logged_once_shown_and_opens_help_on_request() {
        for open_help in [true, false] {
            let notice = Answer {
                open_help,
                shown: Mutex::new(Vec::new()),
            };
            let (opener, record) = recording_opener();
            let log = logged(|| {
                assert_eq!(
                    report(&forced_failure(), "de-CH", &notice, &opener),
                    Cause::Window
                );
            });
            let errors = test_support::error_log_lines(&log);
            assert_eq!(errors.len(), 1, "{log}");
            assert!(errors[0].contains("the app could not start"), "{log}");
            assert!(errors[0].contains("cause=\"window\""), "{log}");
            assert!(errors[0].contains("locale=\"de-CH\""), "{log}");
            assert!(errors[0].contains(FORCE_FAILURE_VAR), "{log}");
            let shown = notice.shown.lock().unwrap();
            assert_eq!(*shown, vec![message("de-CH", Cause::Window)]);
            assert_eq!(
                *record.lock().unwrap(),
                if open_help {
                    vec![HELP_URL.to_owned()]
                } else {
                    vec![]
                }
            );
        }
    }

    #[test]
    fn r_3_6_139_a_help_page_that_wont_open_is_a_warning_not_an_error() {
        let notice = Answer {
            open_help: true,
            shown: Mutex::new(Vec::new()),
        };
        let opener = crate::attach::FileOpener::default();
        opener.replace(|_| Err(std::io::Error::other("no browser")));
        let log = logged(|| {
            report(&forced_failure(), "en-US", &notice, &opener);
        });
        assert_eq!(test_support::error_log_lines(&log).len(), 1, "{log}");
        assert!(
            log.contains("could not open the help page: no browser"),
            "{log}"
        );
    }
}
