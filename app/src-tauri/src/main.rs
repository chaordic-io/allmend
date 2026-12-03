// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desktop app's entry point; everything else is in the library (`vault_app`).

// No console window next to the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = vault_app::run() {
        eprintln!("the app could not start: {error}");
        std::process::exit(1);
    }
}
