// SPDX-License-Identifier: AGPL-3.0-or-later
//! The worker's memory limit (R-3.2.48): the module's memory may grow to 512 MiB and no
//! further, so a page that allocates without end traps instead of taking the tab's memory.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-link-arg=--max-memory=536870912");
    }
}
