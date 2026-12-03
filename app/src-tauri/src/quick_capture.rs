// SPDX-License-Identifier: AGPL-3.0-or-later
//! The global quick-capture hotkey (docs/spec/06-ux.md "Quick capture", "Desktop specifics").
//!
//! It is registered through the OS's global-shortcut API (tauri-plugin-global-shortcut). On Linux
//! that API is X11 only, so under Wayland the hotkey is not registered; there the fallback is
//! binding a system shortcut to `allmend add --gui`. A hotkey another app already holds is not
//! registered either. Neither is an error: the app works without it, and `app_info` says so.

use tauri::{App, Emitter, Manager, Runtime};

/// The hotkey: Ctrl+Shift+Space, or Cmd+Shift+Space on macOS
/// (assumed 2026-11-25, not confirmed; docs/SPEC.md R-3.6.4).
pub const ACCELERATOR: &str = "CommandOrControl+Shift+Space";

/// The event the UI listens for (`app/src/platform/tauri.ts`).
pub const EVENT: &str = "shell://quick-capture";

/// Whether the hotkey is active, for `app_info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registration {
    /// True when the OS accepted the hotkey.
    pub registered: bool,
}

/// True when the desktop session is Wayland, where the global-shortcut API can't grab keys.
#[must_use]
pub fn is_wayland(session_type: Option<&str>, wayland_display: Option<&str>) -> bool {
    session_type.is_some_and(|t| t.eq_ignore_ascii_case("wayland"))
        || wayland_display.is_some_and(|d| !d.is_empty())
}

/// Registers the hotkey unless the session is Wayland, where the X11 grab would only work while
/// one of the app's own windows has focus, which is no global hotkey at all.
pub fn decide(wayland: bool, register: impl FnOnce() -> bool) -> Registration {
    Registration {
        registered: !wayland && register(),
    }
}

fn wayland_session() -> bool {
    cfg!(target_os = "linux")
        && is_wayland(
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
            std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        )
}

/// Shows and focuses the main window, then asks the UI to open quick capture.
pub fn open_capture<R: Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(window) = app.get_webview_window(crate::start::MAIN_WINDOW) {
        // Best effort: a window that can't be raised still receives the event.
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    // Emitting fails only when the app is shutting down.
    let _ = app.emit(EVENT, ());
}

/// Installs the global-shortcut plugin and registers the hotkey where the platform allows it.
///
/// # Errors
/// When the plugin itself can't be installed.
#[cfg(desktop)]
pub fn install<R: Runtime>(app: &mut App<R>) -> tauri::Result<()> {
    use tauri_plugin_global_shortcut::{Builder, GlobalShortcutExt, ShortcutState};

    let plugin = Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                open_capture(app);
            }
        })
        .build();
    app.handle().plugin(plugin)?;
    let registration = decide(wayland_session(), || {
        app.global_shortcut().register(ACCELERATOR).is_ok()
    });
    app.manage(registration);
    Ok(())
}

/// Mobile has no global hotkey; capture comes from widgets and the share sheet (phase 3).
///
/// # Errors
/// Never; the signature matches the desktop one.
#[cfg(mobile)]
pub fn install<R: Runtime>(app: &mut App<R>) -> tauri::Result<()> {
    app.manage(Registration { registered: false });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{decide, is_wayland};

    #[test]
    fn r_3_6_4_registers_only_outside_wayland_and_reports_failure() {
        assert!(decide(false, || true).registered);
        assert!(
            !decide(false, || false).registered,
            "a hotkey another app holds"
        );
        assert!(
            !decide(true, || panic!("must not try under Wayland")).registered,
            "Wayland"
        );
    }

    #[test]
    fn r_3_6_4_detects_a_wayland_session() {
        assert!(is_wayland(Some("wayland"), None));
        assert!(is_wayland(Some("Wayland"), None));
        assert!(is_wayland(None, Some("wayland-0")));
        assert!(!is_wayland(Some("x11"), None));
        assert!(!is_wayland(Some("x11"), Some("")));
        assert!(!is_wayland(None, None));
    }
}
