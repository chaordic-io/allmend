// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Rust↔TypeScript bridge, end to end through Tauri's IPC layer: a command invoked as the
//! webview invokes it answers with exactly the JSON the TypeScript decoder is tested against
//! (`app/src/platform/fixtures/app-info.json`, `app/src/platform/api.test.ts`). It runs with the
//! app's real config and capabilities (`tauri.conf.json`, `capabilities/`).

use tauri::http::HeaderMap;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
use tauri::webview::{InvokeRequest, WebviewWindowBuilder};
use tauri::{Manager, WebviewUrl};
use vault_app::quick_capture::Registration;

/// The app's own pages (Tauri's custom protocol on Linux and macOS).
const APP_ORIGIN: &str = "tauri://localhost";

const FIXTURE: &str = include_str!("../../src/platform/fixtures/app-info.json");

/// Invokes a command as a page at `origin` would.
fn invoke(cmd: &str, origin: &str) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let app =
        vault_app::with_commands(mock_builder()).build(tauri::generate_context!(test = true))?;
    // What `quick_capture::install` manages in the real app.
    app.manage(Registration { registered: true });
    let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).build()?;
    let request = InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: origin.parse()?,
        body: InvokeBody::default(),
        headers: HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    let response = get_ipc_response(&webview, request).map_err(|e| e.to_string())?;
    Ok(response.deserialize::<serde_json::Value>()?)
}

#[test]
fn app_info_crosses_the_bridge_as_the_typescript_side_expects()
-> Result<(), Box<dyn std::error::Error>> {
    let mut expected: serde_json::Value = serde_json::from_str(FIXTURE)?;
    expected["appVersion"] = env!("CARGO_PKG_VERSION").into();
    assert_eq!(invoke("app_info", APP_ORIGIN)?, expected);
    Ok(())
}

#[test]
fn an_unknown_command_is_rejected() {
    // The UI maps this rejection to a CoreError (app/src/core/tauri.test.ts).
    // (core_list_vaults was the example until the core commands were registered.)
    assert!(invoke("core_no_such_command", APP_ORIGIN).is_err());
}

#[test]
fn a_remote_page_cannot_call_the_shell() {
    // R-3.6.12, E7: only the app's own pages reach its commands; no capability grants remote URLs.
    assert!(invoke("app_info", "https://example.com").is_err());
}

#[test]
fn r_3_6_4_the_hotkey_asks_the_ui_to_open_quick_capture() -> Result<(), Box<dyn std::error::Error>>
{
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tauri::Listener;

    let app =
        vault_app::with_commands(mock_builder()).build(tauri::generate_context!(test = true))?;
    let _window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).build()?;
    let heard = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&heard);
    app.listen_any(vault_app::quick_capture::EVENT, move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    vault_app::quick_capture::open_capture(app.handle());
    assert_eq!(heard.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn r_3_6_52_the_app_may_open_the_print_dialog_and_a_remote_page_may_not() {
    // On macOS Tauri's window.print() invokes this (R-3.6.52); the capability grants only it.
    assert!(invoke("plugin:webview|print", APP_ORIGIN).is_ok());
    assert!(invoke("plugin:webview|print", "https://example.com").is_err());
    // No other webview command is granted.
    assert!(invoke("plugin:webview|set_webview_zoom", APP_ORIGIN).is_err());
}

#[test]
fn r_3_6_73_a_capture_asked_for_at_start_is_taken_once() -> Result<(), Box<dyn std::error::Error>> {
    use vault_app::instance::PendingCapture;

    assert_eq!(invoke("take_capture_request", APP_ORIGIN)?, false);
    let app =
        vault_app::with_commands(mock_builder()).build(tauri::generate_context!(test = true))?;
    // What `run` does for `allmend-app --capture`.
    app.state::<PendingCapture>().ask();
    let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).build()?;
    let take = || -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        let request = InvokeRequest {
            cmd: "take_capture_request".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: APP_ORIGIN.parse()?,
            body: InvokeBody::default(),
            headers: HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        let response = get_ipc_response(&webview, request).map_err(|e| e.to_string())?;
        Ok(response.deserialize::<serde_json::Value>()?)
    };
    assert_eq!(take()?, true);
    assert_eq!(take()?, false);
    Ok(())
}

#[test]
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

// R-3.6.149: an item of the macOS menu's "Open Recent" asks the page to open its vault's folder,
// by the event name the page listens for; "Clear Menu" empties the list.
#[test]
fn r_3_6_149_open_recent_asks_the_page_and_clear_menu_empties_it()
-> Result<(), Box<dyn std::error::Error>> {
    use std::sync::Arc;
    use tauri::Listener;
    use vault_app::menu;

    let app =
        vault_app::with_commands(mock_builder()).build(tauri::generate_context!(test = true))?;
    let _window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).build()?;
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
    // A recent vault's item asks the page to open its folder.
    let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let record = Arc::clone(&asked);
    app.listen_any(menu::OPEN_RECENT_EVENT, move |event| {
        record
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(event.payload().to_owned());
    });
    // The page listens for the same name (`app/src/platform/tauri.ts` `OPEN_RECENT_EVENT`).
    assert!(
        include_str!("../../src/platform/tauri.ts").contains(&format!(
            "OPEN_RECENT_EVENT = \"{}\"",
            menu::OPEN_RECENT_EVENT
        ))
    );
    menu::on_menu(app.handle(), "open-recent:/home/me/Notes");
    assert_eq!(
        *asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        [r#""/home/me/Notes""#]
    );
    // "Clear Menu" empties the list.
    menu::on_menu(app.handle(), menu::CLEAR_RECENT);
    assert_eq!(vaults.recent(), Vec::new());
    Ok(())
}

#[test]
fn r_3_6_107_the_page_may_close_its_window() {
    assert!(invoke("close_window", APP_ORIGIN).is_ok());
    assert!(invoke("close_window", "https://example.com").is_err());
}

#[test]
fn r_3_6_107_the_page_sends_the_menu_s_labels_as_the_typescript_side_does()
-> Result<(), Box<dyn std::error::Error>> {
    let app =
        vault_app::with_commands(mock_builder()).build(tauri::generate_context!(test = true))?;
    let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).build()?;
    let request = |body: serde_json::Value| -> Result<_, Box<dyn std::error::Error>> {
        Ok(InvokeRequest {
            cmd: "set_menu_labels".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: APP_ORIGIN.parse()?,
            body: InvokeBody::Json(body),
            headers: HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        })
    };
    // `app/src/platform/tauri.ts` sends `{ labels: { <id>: <text> } }`; off macOS nothing changes.
    let sent = serde_json::json!({ "labels": { "closeTab": "Tab schließen", "copy": "Kopieren" } });
    assert!(get_ipc_response(&webview, request(sent)?).is_ok());
    assert!(get_ipc_response(&webview, request(serde_json::json!({}))?).is_err());
    Ok(())
}
