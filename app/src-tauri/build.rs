// SPDX-License-Identifier: AGPL-3.0-or-later
//! Generates the Tauri context (config, capabilities, icons) at build time.

fn main() {
    tauri_build::build();
}
