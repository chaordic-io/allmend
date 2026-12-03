// SPDX-License-Identifier: AGPL-3.0-or-later
//! The parent's reader of the helper's output (R-3.2.48): any bytes, and no panic; a line it
//! reads writes back as a line that reads the same.
#![no_main]

use libfuzzer_sys::fuzz_target;
use vault_core::pdf::protocol::parse;

fuzz_target!(|data: &[u8]| {
    if let Some(line) = parse(data) {
        assert_eq!(parse(line.to_json().as_bytes()), Some(line));
    }
});
