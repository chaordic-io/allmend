// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desktop app's entry point; everything else is in the library (`vault_app`).

// No console window next to the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = vault_app::run() {
        // Logged and told in a native message box, with the help page (R-3.6.139).
        vault_app::start::report(
            &error,
            vault_app::start::system_locale(),
            &vault_app::start::NativeNotice,
            &vault_app::attach::FileOpener::default(),
        );
        std::process::exit(1);
    }
}
