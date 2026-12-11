// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app menu (R-3.6.107; docs/decisions/2026-12-01-on-macos-cmd-w-closes-the-active-tab-and-the-window-only-whe.md).
//!
//! On macOS a native menu's key takes it before the page, and Tauri's default menu has "Close
//! Window" on Cmd+W, so Cmd+W closed the window, not the tab. There the app carries its own menu:
//! the standard items (the app's, Edit's: without them Cmd+C and Cmd+V do nothing in a macOS
//! webview, View's, Window's, Help's; Window and Help registered as the system's, so macOS adds
//! its window list and help search to them) and a File menu whose "Close Tab" (Cmd+W) asks the page to close the
//! shown tab ([`CLOSE_TAB_EVENT`]; with one tab left the page closes the window) and whose "Close
//! Window" (Shift+Cmd+W) closes the window. Linux and Windows keep what they have (no menu), so
//! the UI's own `Mod-W` rule holds there. Which menu a system gets is data ([`MenuKind::for_os`]),
//! not `cfg`s; the labels come from the UI's catalogues ([`set_menu_labels`]), English until the
//! UI has sent them. The File menu also has "Open Recent" (R-3.6.149): the vaults closed on this
//! device, newest first, and "Clear Menu"; it is built again whenever that list changes
//! ([`refresh`]).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};

use tauri::menu::{
    AboutMetadata, HELP_SUBMENU_ID, Menu, MenuItem, PredefinedMenuItem, Submenu, WINDOW_SUBMENU_ID,
};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::core::{RecentVault, Vaults};

/// The event "Close Tab" sends the page (`app/src/platform/tauri.ts`).
pub const CLOSE_TAB_EVENT: &str = "shell://close-tab";

/// The ids of the menu's own items, in its menu events.
pub const CLOSE_TAB: &str = "close-tab";
/// See [`CLOSE_TAB`].
pub const CLOSE_WINDOW: &str = "close-window";
/// See [`CLOSE_TAB`]: "Clear Menu" under "Open Recent" (R-3.6.149).
pub const CLEAR_RECENT: &str = "clear-recent";
/// The id prefix of a recent vault's item in "Open recent": `open-recent:<its folder>`. The folder,
/// not its place in the list: a menu not yet built again after the list changed must not open
/// another vault (R-3.6.149).
pub const OPEN_RECENT_PREFIX: &str = "open-recent:";

/// The event a recent vault's item sends the page, with the vault's folder: the page opens it
/// through `core_open_recent_vault`, as its own vault menu does (`app/src/platform/tauri.ts`).
pub const OPEN_RECENT_EVENT: &str = "shell://open-recent";

/// Which menu the app carries on a system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    /// What the platform gives a Tauri app: no menu on Linux and Windows.
    Platform,
    /// macOS: the app's own menu, with "Close Tab" on Cmd+W.
    Tabs,
}

impl MenuKind {
    /// The menu for the system `os` names (`std::env::consts::OS`).
    #[must_use]
    pub fn for_os(os: &str) -> Self {
        if os == "macos" {
            Self::Tabs
        } else {
            Self::Platform
        }
    }
}

/// A label of the menu: its id in what the UI sends (the catalogue key after `menu.`) and its
/// English text, used until the UI has sent the user's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Label {
    /// The about label.
    About,
    /// The services label.
    Services,
    /// The hide label.
    Hide,
    /// The hide others label.
    HideOthers,
    /// The show all label.
    ShowAll,
    /// The quit label.
    Quit,
    /// The file label.
    File,
    /// The close tab label.
    CloseTab,
    /// The close window label.
    CloseWindow,
    /// The open recent label (R-3.6.149).
    OpenRecent,
    /// The clear recent label: macOS's "Clear Menu".
    ClearRecent,
    /// The edit label.
    Edit,
    /// The undo label.
    Undo,
    /// The redo label.
    Redo,
    /// The cut label.
    Cut,
    /// The copy label.
    Copy,
    /// The paste label.
    Paste,
    /// The select all label.
    SelectAll,
    /// The view label.
    View,
    /// The full screen label.
    FullScreen,
    /// The window label.
    Window,
    /// The minimize label.
    Minimize,
    /// The zoom label.
    Zoom,
    /// The help label.
    Help,
    /// The About box's licence line (R-3.6.145; macOS shows it among the credits).
    AboutLicence,
    /// The About box's source line: where the source code is.
    AboutSource,
    /// The About box's line saying where the third-party licences are.
    AboutNotices,
}

impl Label {
    /// Every label: the menu's, in its order, then the About box's lines ([`Self::CREDITS`]).
    pub const ALL: [Self; 27] = [
        Self::About,
        Self::Services,
        Self::Hide,
        Self::HideOthers,
        Self::ShowAll,
        Self::Quit,
        Self::File,
        Self::CloseTab,
        Self::CloseWindow,
        Self::OpenRecent,
        Self::ClearRecent,
        Self::Edit,
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::SelectAll,
        Self::View,
        Self::FullScreen,
        Self::Window,
        Self::Minimize,
        Self::Zoom,
        Self::Help,
        Self::AboutLicence,
        Self::AboutSource,
        Self::AboutNotices,
    ];

    /// The About box's credits, in order (R-3.6.145).
    pub const CREDITS: [Self; 3] = [Self::AboutLicence, Self::AboutSource, Self::AboutNotices];

    /// Its id in what the UI sends (`app/src/shell/appMenu.ts`).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::About => "about",
            Self::Services => "services",
            Self::Hide => "hide",
            Self::HideOthers => "hideOthers",
            Self::ShowAll => "showAll",
            Self::Quit => "quit",
            Self::File => "file",
            Self::CloseTab => "closeTab",
            Self::CloseWindow => "closeWindow",
            Self::OpenRecent => "openRecent",
            Self::ClearRecent => "clearRecent",
            Self::Edit => "edit",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Cut => "cut",
            Self::Copy => "copy",
            Self::Paste => "paste",
            Self::SelectAll => "selectAll",
            Self::View => "view",
            Self::FullScreen => "fullScreen",
            Self::Window => "window",
            Self::Minimize => "minimize",
            Self::Zoom => "zoom",
            Self::Help => "help",
            Self::AboutLicence => "aboutLicence",
            Self::AboutSource => "aboutSource",
            Self::AboutNotices => "aboutNotices",
        }
    }

    /// Its key in the UI's catalogues: `menu.<id>` for a menu item; the About box's lines are
    /// Settings → About's own texts (R-3.6.145), which say the same.
    #[must_use]
    pub fn catalogue_key(self) -> String {
        match self {
            Self::AboutLicence => "about.licence".to_owned(),
            Self::AboutSource => "about.sourceAt".to_owned(),
            Self::AboutNotices => "about.noticesInSettings".to_owned(),
            _ => format!("menu.{}", self.id()),
        }
    }

    /// Its English text, as macOS names the standard items.
    #[must_use]
    pub const fn english(self) -> &'static str {
        match self {
            Self::About => "About Allmend",
            Self::Services => "Services",
            Self::Hide => "Hide Allmend",
            Self::HideOthers => "Hide Others",
            Self::ShowAll => "Show All",
            Self::Quit => "Quit Allmend",
            Self::File => "File",
            Self::CloseTab => "Close Tab",
            Self::CloseWindow => "Close Window",
            Self::OpenRecent => "Open Recent",
            Self::ClearRecent => "Clear Menu",
            Self::Edit => "Edit",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::SelectAll => "Select All",
            Self::View => "View",
            Self::FullScreen => "Enter Full Screen",
            Self::Window => "Window",
            Self::Minimize => "Minimize",
            Self::Zoom => "Zoom",
            Self::Help => "Help",
            Self::AboutLicence => "Allmend is free software under the GNU AGPL 3.0 or later.",
            // The repository named in the crates' metadata (Cargo.toml `repository`).
            Self::AboutSource => concat!("Source code: ", env!("CARGO_PKG_REPOSITORY")),
            Self::AboutNotices => {
                "The licenses of the third-party software it includes are in Settings, under “About Allmend”."
            }
        }
    }
}

/// The menu's texts: the UI's, by [`Label::id`], else English. A text the UI sent empty, or an
/// id it doesn't know, is ignored, so the menu never shows a blank item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Labels(HashMap<Label, String>);

impl Labels {
    /// The labels from what the UI sent.
    #[must_use]
    pub fn from_ui(sent: &BTreeMap<String, String>) -> Self {
        Self(
            Label::ALL
                .iter()
                .filter_map(|label| {
                    let text = sent.get(label.id())?.trim();
                    (!text.is_empty()).then(|| (*label, text.to_owned()))
                })
                .collect(),
        )
    }

    /// The text of `label`.
    #[must_use]
    pub fn text(&self, label: Label) -> &str {
        self.0.get(&label).map_or(label.english(), String::as_str)
    }

    /// The About box's credits (R-3.6.145): the licence line, where the source is and where the
    /// third-party licences are, one per line. macOS shows them under the copyright.
    #[must_use]
    pub fn credits(&self) -> String {
        Label::CREDITS.map(|label| self.text(label)).join("\n")
    }
}

/// A standard item, which the system carries out itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standard {
    /// The system's about item.
    About,
    /// The system's services item.
    Services,
    /// The system's hide item.
    Hide,
    /// The system's hide others item.
    HideOthers,
    /// The system's show all item.
    ShowAll,
    /// The system's quit item.
    Quit,
    /// The system's undo item.
    Undo,
    /// The system's redo item.
    Redo,
    /// The system's cut item.
    Cut,
    /// The system's copy item.
    Copy,
    /// The system's paste item.
    Paste,
    /// The system's select all item.
    SelectAll,
    /// The system's full screen item.
    FullScreen,
    /// The system's minimize item.
    Minimize,
    /// The system's zoom item.
    Zoom,
}

/// An entry of a submenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// One of the app's own items: its id in menu events, its label and its key.
    Own {
        /// Its id in menu events.
        id: &'static str,
        /// Its label.
        label: Label,
        /// Its key, in Tauri's accelerator syntax.
        accelerator: &'static str,
    },
    /// A standard item and its label.
    Standard(Standard, Label),
    /// A line between groups of items.
    Separator,
    /// "Open Recent" (R-3.6.149): a submenu of the recent vaults, by name, newest first, then a
    /// line and "Clear Menu" (unavailable while the list is empty).
    Recent,
}

/// A submenu: its label and entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmenuSpec {
    /// None for the app's menu, which macOS names after the app.
    pub label: Option<Label>,
    /// The id the system knows it by, as Tauri's default menu has them: [`WINDOW_SUBMENU_ID`]
    /// and [`HELP_SUBMENU_ID`] make it macOS's Window menu (its window list, Bring All to Front)
    /// and Help menu (its search field); `None` for the others.
    pub system_id: Option<&'static str>,
    /// Its entries, in order.
    pub entries: Vec<Entry>,
}

/// The macOS menu: Tauri's default menu with "Close Window" (Cmd+W, a standard item whose key
/// can't be changed) replaced by the app's "Close Tab" (Cmd+W) and "Close Window" (Shift+Cmd+W).
#[must_use]
pub fn tabs_menu() -> Vec<SubmenuSpec> {
    use Entry::{Own, Separator};
    let standard = |item: Standard, label: Label| Entry::Standard(item, label);
    vec![
        SubmenuSpec {
            label: None,
            system_id: None,
            entries: vec![
                standard(Standard::About, Label::About),
                Separator,
                standard(Standard::Services, Label::Services),
                Separator,
                standard(Standard::Hide, Label::Hide),
                standard(Standard::HideOthers, Label::HideOthers),
                standard(Standard::ShowAll, Label::ShowAll),
                Separator,
                standard(Standard::Quit, Label::Quit),
            ],
        },
        SubmenuSpec {
            label: Some(Label::File),
            system_id: None,
            entries: vec![
                Own {
                    id: CLOSE_TAB,
                    label: Label::CloseTab,
                    accelerator: "CmdOrCtrl+W",
                },
                Own {
                    id: CLOSE_WINDOW,
                    label: Label::CloseWindow,
                    accelerator: "Shift+CmdOrCtrl+W",
                },
                Separator,
                Entry::Recent,
            ],
        },
        SubmenuSpec {
            label: Some(Label::Edit),
            system_id: None,
            entries: vec![
                standard(Standard::Undo, Label::Undo),
                standard(Standard::Redo, Label::Redo),
                Separator,
                standard(Standard::Cut, Label::Cut),
                standard(Standard::Copy, Label::Copy),
                standard(Standard::Paste, Label::Paste),
                standard(Standard::SelectAll, Label::SelectAll),
            ],
        },
        SubmenuSpec {
            label: Some(Label::View),
            system_id: None,
            entries: vec![standard(Standard::FullScreen, Label::FullScreen)],
        },
        SubmenuSpec {
            label: Some(Label::Window),
            system_id: Some(WINDOW_SUBMENU_ID),
            entries: vec![
                standard(Standard::Minimize, Label::Minimize),
                standard(Standard::Zoom, Label::Zoom),
            ],
        },
        // Empty, as Tauri's default on macOS: the system puts its help search in it.
        SubmenuSpec {
            label: Some(Label::Help),
            system_id: Some(HELP_SUBMENU_ID),
            entries: vec![],
        },
    ]
}

fn standard_item<R: Runtime>(
    app: &AppHandle<R>,
    item: Standard,
    text: &str,
    labels: &Labels,
) -> tauri::Result<PredefinedMenuItem<R>> {
    let text = Some(text);
    match item {
        Standard::About => {
            let info = app.package_info();
            let metadata = AboutMetadata {
                name: Some(info.name.clone()),
                version: Some(info.version.to_string()),
                copyright: app.config().bundle.copyright.clone(),
                credits: Some(labels.credits()),
                ..Default::default()
            };
            PredefinedMenuItem::about(app, text, Some(metadata))
        }
        Standard::Services => PredefinedMenuItem::services(app, text),
        Standard::Hide => PredefinedMenuItem::hide(app, text),
        Standard::HideOthers => PredefinedMenuItem::hide_others(app, text),
        Standard::ShowAll => PredefinedMenuItem::show_all(app, text),
        Standard::Quit => PredefinedMenuItem::quit(app, text),
        Standard::Undo => PredefinedMenuItem::undo(app, text),
        Standard::Redo => PredefinedMenuItem::redo(app, text),
        Standard::Cut => PredefinedMenuItem::cut(app, text),
        Standard::Copy => PredefinedMenuItem::copy(app, text),
        Standard::Paste => PredefinedMenuItem::paste(app, text),
        Standard::SelectAll => PredefinedMenuItem::select_all(app, text),
        Standard::FullScreen => PredefinedMenuItem::fullscreen(app, text),
        Standard::Minimize => PredefinedMenuItem::minimize(app, text),
        Standard::Zoom => PredefinedMenuItem::maximize(app, text),
    }
}

/// The "Open Recent" submenu (R-3.6.149): `recent` by name, each item's id its folder after
/// [`OPEN_RECENT_PREFIX`], then "Clear Menu".
fn recent_submenu<R: Runtime>(
    app: &AppHandle<R>,
    labels: &Labels,
    recent: &[RecentVault],
) -> tauri::Result<Submenu<R>> {
    let submenu = Submenu::new(app, labels.text(Label::OpenRecent), true)?;
    for vault in recent {
        submenu.append(&MenuItem::with_id(
            app,
            recent_id(vault),
            &vault.name,
            // One that can't be reached now is shown, unavailable: it is never made a vault.
            vault.path.join(vault_core::vault::VAULT_DIR).is_dir(),
            None::<&str>,
        )?)?;
    }
    if !recent.is_empty() {
        submenu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    submenu.append(&MenuItem::with_id(
        app,
        CLEAR_RECENT,
        labels.text(Label::ClearRecent),
        !recent.is_empty(),
        None::<&str>,
    )?)?;
    Ok(submenu)
}

/// Builds the menu `spec` describes, with `labels`' texts and `recent` in "Open Recent".
///
/// # Errors
/// When the system refuses a menu item.
pub fn build<R: Runtime>(
    app: &AppHandle<R>,
    spec: &[SubmenuSpec],
    labels: &Labels,
    recent: &[RecentVault],
) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;
    for sub in spec {
        let title = sub.label.map_or_else(
            || app.package_info().name.clone(),
            |l| labels.text(l).to_owned(),
        );
        let submenu = match sub.system_id {
            Some(id) => Submenu::with_id(app, id, title, true)?,
            None => Submenu::new(app, title, true)?,
        };
        for entry in &sub.entries {
            match *entry {
                Entry::Own {
                    id,
                    label,
                    accelerator,
                } => submenu.append(&MenuItem::with_id(
                    app,
                    id,
                    labels.text(label),
                    true,
                    Some(accelerator),
                )?)?,
                Entry::Standard(item, label) => {
                    submenu.append(&standard_item(app, item, labels.text(label), labels)?)?;
                }
                Entry::Separator => submenu.append(&PredefinedMenuItem::separator(app)?)?,
                Entry::Recent => submenu.append(&recent_submenu(app, labels, recent)?)?,
            }
        }
        menu.append(&submenu)?;
    }
    Ok(menu)
}

/// The id of `vault`'s item in "Open Recent" (`open-recent:<its folder>`).
#[must_use]
pub fn recent_id(vault: &RecentVault) -> String {
    format!("{OPEN_RECENT_PREFIX}{}", vault.path.display())
}

/// The vault a recent item's id names (`open-recent:<its folder>`), while the list as it is now
/// still holds it; none once it left the list (opened another way, or the list cleared), even
/// from a menu not yet built again.
#[must_use]
pub fn recent_of(id: &str, recent: &[RecentVault]) -> Option<RecentVault> {
    let folder = id.strip_prefix(OPEN_RECENT_PREFIX)?;
    recent
        .iter()
        .find(|v| v.path.display().to_string() == folder)
        .cloned()
}

/// Carries out one of the app's own items: "Close Tab" asks the page, "Close Window" closes the
/// window as its close button does; a recent vault's item asks the page to open it, "Clear Menu"
/// empties the list (R-3.6.149). Other ids (the standard items') are the system's.
pub fn on_menu<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if let Some(vault) = recent_of(id, &app.state::<Vaults>().recent()) {
        // Emitting fails only when the app is shutting down.
        let _ = app.emit(OPEN_RECENT_EVENT, vault.path.display().to_string());
        return;
    }
    match id {
        // Emitting fails only when the app is shutting down.
        CLOSE_TAB => {
            let _ = app.emit(CLOSE_TAB_EVENT, ());
        }
        CLOSE_WINDOW => {
            if let Some(window) = app.get_webview_window(crate::start::MAIN_WINDOW) {
                // A window already closing can't be closed again: nothing to do.
                let _ = window.close();
            }
        }
        CLEAR_RECENT => {
            app.state::<Vaults>().clear_recent();
            refresh(app);
        }
        _ => {}
    }
}

/// The labels the UI sent last, so a menu built again for a new recent list keeps the user's
/// language.
#[derive(Debug, Default)]
pub struct MenuLabels(Mutex<Labels>);

impl MenuLabels {
    fn get(&self) -> Labels {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set(&self, labels: Labels) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = labels;
    }
}

/// Builds the menu again where the app has its own (macOS), with the labels the UI sent and the
/// recent vaults as they are now (R-3.6.149); elsewhere nothing happens. A menu the system
/// refuses keeps the one before, after one warning.
pub fn refresh<R: Runtime>(app: &AppHandle<R>) {
    if !has_own_menu(app) {
        return;
    }
    let handle = app.clone();
    // Menus are the main thread's; the commands that change the list run on workers.
    let scheduled = app.run_on_main_thread(move || {
        let labels = handle.state::<MenuLabels>().get();
        let recent = handle.state::<Vaults>().recent();
        if let Err(error) =
            build(&handle, &tabs_menu(), &labels, &recent).and_then(|m| handle.set_menu(m))
        {
            tracing::warn!("the menu could not be built again: {error}");
        }
    });
    if let Err(error) = scheduled {
        tracing::warn!("the menu could not be built again: {error}");
    }
}

/// Whether the app has its own menu: [`install`] put one there ([`MenuKind::Tabs`], macOS). Only
/// then is it built again; an app built without it (the bridge tests' fixture) has none to
/// rebuild, so a test thread never builds a menu, which macOS allows only on the main thread
/// (found on the first macOS gate run, 2026-12-11).
fn has_own_menu<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.menu().is_some()
}

/// Puts the app's menu on a builder where the system gets one ([`MenuKind::Tabs`]).
#[must_use]
pub fn install<R: Runtime>(builder: tauri::Builder<R>, kind: MenuKind) -> tauri::Builder<R> {
    match kind {
        MenuKind::Platform => builder,
        MenuKind::Tabs => builder
            .menu(|app| build(app, &tabs_menu(), &Labels::default(), &[]))
            .on_menu_event(|app, event| on_menu(app, event.id().as_ref())),
    }
}

/// The page closes the window: "Close Tab" with one tab left (macOS), as the close button does.
///
/// # Errors
/// When the window can't be closed.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri passes the calling window by value.
pub fn close_window<R: Runtime>(window: tauri::Window<R>) -> tauri::Result<()> {
    window.close()
}

/// The page sends the menu's labels in the user's language (and again when it changes); the
/// menu is rebuilt with them where the app has its own. Elsewhere nothing happens.
///
/// # Errors
/// When the system refuses the new menu.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri passes command arguments by value.
pub fn set_menu_labels<R: Runtime>(
    app: AppHandle<R>,
    labels: BTreeMap<String, String>,
) -> tauri::Result<()> {
    let labels = Labels::from_ui(&labels);
    app.state::<MenuLabels>().set(labels.clone());
    if has_own_menu(&app) {
        let recent = app.state::<Vaults>().recent();
        app.set_menu(build(&app, &tabs_menu(), &labels, &recent)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(spec: &[SubmenuSpec]) -> Vec<(&'static str, Label, &'static str)> {
        spec.iter()
            .flat_map(|s| s.entries.iter())
            .filter_map(|e| match *e {
                Entry::Own {
                    id,
                    label,
                    accelerator,
                } => Some((id, label, accelerator)),
                _ => None,
            })
            .collect()
    }

    fn standard(spec: &[SubmenuSpec]) -> Vec<Standard> {
        spec.iter()
            .flat_map(|s| s.entries.iter())
            .filter_map(|e| match *e {
                Entry::Standard(item, _) => Some(item),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn r_3_6_107_only_macos_gets_the_apps_menu() {
        assert_eq!(MenuKind::for_os("macos"), MenuKind::Tabs);
        for os in ["linux", "windows", "freebsd", "ios", "android"] {
            assert_eq!(MenuKind::for_os(os), MenuKind::Platform, "{os}");
        }
    }

    #[test]
    fn r_3_6_107_cmd_w_closes_the_tab_and_shift_cmd_w_the_window() {
        let spec = tabs_menu();
        assert_eq!(
            own(&spec),
            vec![
                (CLOSE_TAB, Label::CloseTab, "CmdOrCtrl+W"),
                (CLOSE_WINDOW, Label::CloseWindow, "Shift+CmdOrCtrl+W"),
            ]
        );
        // Both are in the File menu, followed by "Open Recent" (R-3.6.149, which added it).
        let file = spec.iter().find(|s| s.label == Some(Label::File));
        assert_eq!(file.map(|f| f.entries.len()), Some(4));
    }

    #[test]
    fn r_3_6_149_the_file_menu_ends_with_open_recent() {
        let spec = tabs_menu();
        let file = spec.iter().find(|s| s.label == Some(Label::File));
        assert_eq!(
            file.and_then(|f| f.entries.last().copied()),
            Some(Entry::Recent)
        );
        // Only the File menu has it.
        let count = spec
            .iter()
            .flat_map(|s| s.entries.iter())
            .filter(|e| **e == Entry::Recent)
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn r_3_6_149_a_recent_item_names_its_vault_by_its_folder() {
        let recent = vec![
            RecentVault {
                path: "/home/me/Work".into(),
                name: "Work".into(),
                closed: 2,
            },
            RecentVault {
                path: "/home/me/Notes".into(),
                name: "Notes".into(),
                closed: 1,
            },
        ];
        // By its folder, not its place (R-3.6.149: a stale menu must not open another vault).
        assert_eq!(recent_id(&recent[1]), "open-recent:/home/me/Notes");
        assert_eq!(
            recent_of("open-recent:/home/me/Notes", &recent).map(|v| v.path),
            Some("/home/me/Notes".into())
        );
        assert_eq!(
            recent_of(&recent_id(&recent[0]), &recent).map(|v| v.name),
            Some("Work".into())
        );
        // A folder the list no longer has, or an id of another item, names none.
        assert_eq!(recent_of("open-recent:/home/me/Gone", &recent), None);
        assert_eq!(recent_of("open-recent:1", &recent), None);
        assert_eq!(recent_of(&recent_id(&recent[0]), &recent[1..]), None);
        assert_eq!(recent_of(CLEAR_RECENT, &recent), None);
        assert_eq!(recent_of(CLOSE_TAB, &recent), None);
    }

    #[test]
    fn r_3_6_107_the_standard_items_stay_edit_s_among_them() {
        let items = standard(&tabs_menu());
        // Without Edit's items Cmd+C, Cmd+V and Cmd+Z do nothing in a macOS webview.
        for needed in [
            Standard::Undo,
            Standard::Redo,
            Standard::Cut,
            Standard::Copy,
            Standard::Paste,
            Standard::SelectAll,
            Standard::Quit,
            Standard::Hide,
            Standard::About,
            Standard::Minimize,
        ] {
            assert!(items.contains(&needed), "{needed:?}");
        }
        // The first submenu is the app's, named by macOS after the app.
        assert_eq!(tabs_menu().first().map(|s| s.label), Some(None));
        // Window and Help carry the ids Tauri registers as macOS's Window and Help menus, as in
        // its default menu, so the window list and the help search stay; no other does.
        let system: Vec<(Option<Label>, &str)> = tabs_menu()
            .iter()
            .filter_map(|s| s.system_id.map(|id| (s.label, id)))
            .collect();
        assert_eq!(
            system,
            vec![
                (Some(Label::Window), WINDOW_SUBMENU_ID),
                (Some(Label::Help), HELP_SUBMENU_ID)
            ]
        );
    }

    #[test]
    fn r_3_6_107_every_label_has_its_own_id_and_english_text() {
        let mut ids: Vec<&str> = Label::ALL.iter().map(|l| l.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), Label::ALL.len());
        assert!(Label::ALL.iter().all(|l| !l.english().is_empty()));
        // Every label the menu uses is one the UI can send.
        for sub in tabs_menu() {
            for label in sub
                .label
                .into_iter()
                .chain(sub.entries.iter().filter_map(|e| match *e {
                    Entry::Own { label, .. } | Entry::Standard(_, label) => Some(label),
                    Entry::Separator | Entry::Recent => None,
                }))
            {
                assert!(Label::ALL.contains(&label), "{label:?}");
            }
        }
    }

    #[test]
    fn r_3_6_107_the_english_labels_are_the_source_catalogue_s() -> Result<(), serde_json::Error> {
        // The UI sends `menu.<id>` from its catalogues (app/src/shell/appMenu.ts); until it has, the
        // menu shows these, which must say the same.
        let catalogue: HashMap<String, String> =
            serde_json::from_str(include_str!("../../src/i18n/locales/en-US.json"))?;
        for label in Label::ALL {
            let key = label.catalogue_key();
            // The source line's address is the crates' repository (R-3.6.145).
            let text = catalogue
                .get(&key)
                .map(|t| t.replace("{url}", env!("CARGO_PKG_REPOSITORY")));
            assert_eq!(text.as_deref(), Some(label.english()), "{key}");
        }
        let menu_keys = catalogue.keys().filter(|k| k.starts_with("menu.")).count();
        assert_eq!(menu_keys, Label::ALL.len() - Label::CREDITS.len());
        Ok(())
    }

    #[test]
    fn r_3_6_107_the_ui_s_labels_replace_the_english_ones_blank_and_unknown_ignored() {
        let sent: BTreeMap<String, String> = [
            ("closeTab", "Tab schließen"),
            ("copy", "  Kopieren "),
            ("paste", "   "),
            ("nonsense", "x"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let labels = Labels::from_ui(&sent);
        assert_eq!(labels.text(Label::CloseTab), "Tab schließen");
        assert_eq!(labels.text(Label::Copy), "Kopieren");
        assert_eq!(labels.text(Label::Paste), "Paste");
        assert_eq!(labels.text(Label::Quit), "Quit Allmend");
        assert_eq!(Labels::default().text(Label::CloseWindow), "Close Window");
    }

    #[test]
    fn r_3_6_145_the_about_box_names_the_licence_the_source_and_the_notices() {
        let english = Labels::default().credits();
        assert_eq!(
            english.lines().collect::<Vec<_>>(),
            [
                "Allmend is free software under the GNU AGPL 3.0 or later.",
                "Source code: https://github.com/chaordic-io/allmend",
                "The licenses of the third-party software it includes are in Settings, under “About Allmend”.",
            ]
        );
        // The address is the crates' repository, never typed twice.
        assert!(english.contains(env!("CARGO_PKG_REPOSITORY")));
        // In the UI's language once it has sent its texts; a line it left blank stays English.
        let sent: BTreeMap<String, String> = [
            (
                "aboutLicence",
                "Allmend ist freie Software unter der GNU AGPL 3.0 oder neuer.",
            ),
            (
                "aboutSource",
                "Quellcode: https://github.com/chaordic-io/allmend",
            ),
            ("aboutNotices", " "),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let german = Labels::from_ui(&sent).credits();
        assert!(german.starts_with("Allmend ist freie Software"), "{german}");
        assert!(
            german.ends_with("in Settings, under “About Allmend”."),
            "{german}"
        );
    }
}
