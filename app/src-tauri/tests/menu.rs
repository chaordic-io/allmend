// SPDX-License-Identifier: AGPL-3.0-or-later
//! The macOS menu, built as the app builds it (R-3.6.107, R-3.6.149). A test binary of its own
//! with `harness = false` (Cargo.toml), so `main` builds the menu on the process's main thread:
//! macOS lets a menu be made only there, and libtest runs every test on a thread of its own
//! (found on the first macOS gate run, 2026-12-11). It runs on every OS, as before.

use tauri::Manager;
use tauri::WebviewUrl;
use tauri::test::mock_builder;
use tauri::webview::WebviewWindowBuilder;

fn main() {
    let name = "r_3_6_107_the_macos_menu_builds_and_close_tab_asks_the_ui";
    match r_3_6_107_the_macos_menu_builds_and_close_tab_asks_the_ui() {
        Ok(()) => println!("test {name} ... ok"),
        Err(e) => {
            eprintln!("test {name} ... FAILED: {e}");
            std::process::exit(1);
        }
    }
}

fn r_3_6_107_the_macos_menu_builds_and_close_tab_asks_the_ui()
-> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tauri::Listener;
    use vault_app::menu::{self, Labels};

    let app =
        vault_app::with_commands(mock_builder()).build(tauri::generate_context!(test = true))?;
    let _window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).build()?;
    // The UI's German labels, as `set_menu_labels` receives them.
    let sent: BTreeMap<String, String> = [
        ("file", "Ablage"),
        ("closeTab", "Tab schließen"),
        ("openRecent", "Zuletzt geöffnet"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    // Two vaults closed on this device (R-3.6.149), newest first, as `recent.json` keeps them.
    let state = tempfile::tempdir()?;
    let file = state.path().join("recent.json");
    std::fs::write(
        &file,
        serde_json::to_string(&serde_json::json!({ "vaults": [
            { "path": "/home/me/Work", "name": "Work", "closed": 2 },
            { "path": "/home/me/Notes", "name": "Notes", "closed": 1 },
        ] }))?,
    )?;
    let vaults = app.state::<vault_app::core::Vaults>();
    vaults.recent_in(file);
    let built = menu::build(
        app.handle(),
        &menu::tabs_menu(),
        &Labels::from_ui(&sent),
        &vaults.recent(),
    )?;
    let submenus = built.items()?;
    // Six with Help: Tauri's default menu has it, and the decision keeps the other standard items
    // (docs/decisions/2026-12-01-on-macos-cmd-w-closes-the-active-tab-and-the-window-only-whe.md,
    // "Conventions taken during the build"). Window and Help carry the ids macOS registers.
    assert_eq!(submenus.len(), 6);
    let ids: Vec<String> = submenus.iter().map(|s| s.id().0.clone()).collect();
    assert_eq!(
        ids.get(4..),
        Some(
            [
                tauri::menu::WINDOW_SUBMENU_ID.to_owned(),
                tauri::menu::HELP_SUBMENU_ID.to_owned()
            ]
            .as_slice()
        )
    );
    let file = submenus
        .get(1)
        .and_then(|item| item.as_submenu().cloned())
        .ok_or("no File menu")?;
    assert_eq!(file.text()?, "Ablage");
    let texts: Vec<String> = file
        .items()?
        .iter()
        .filter_map(|item| item.as_menuitem().map(tauri::menu::MenuItem::text))
        .collect::<Result<_, _>>()?;
    assert_eq!(texts, ["Tab schließen", "Close Window"]);
    // "Open Recent" ends the File menu: the vaults by name, newest first, then "Clear Menu".
    let recent = file
        .items()?
        .last()
        .and_then(|item| item.as_submenu().cloned())
        .ok_or("no Open Recent")?;
    assert_eq!(recent.text()?, "Zuletzt geöffnet");
    let entries: Vec<String> = recent
        .items()?
        .iter()
        .filter_map(|item| item.as_menuitem().map(tauri::menu::MenuItem::text))
        .collect::<Result<_, _>>()?;
    assert_eq!(entries, ["Work", "Notes", "Clear Menu"]);
    let heard = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&heard);
    app.listen_any(menu::CLOSE_TAB_EVENT, move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    menu::on_menu(app.handle(), menu::CLOSE_TAB);
    // A standard item's id is the system's: nothing is sent.
    menu::on_menu(app.handle(), "copy");
    assert_eq!(heard.load(Ordering::SeqCst), 1);
    Ok(())
}
