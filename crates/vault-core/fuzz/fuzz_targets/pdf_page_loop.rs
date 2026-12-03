// SPDX-License-Identifier: AGPL-3.0-or-later
//! The PDF helper's page loop (R-3.2.48) on any bytes: it ends with a document state, or with
//! pages, skips and done, every line it writes one the parent reads. The time limit is the
//! parent's; libFuzzer's `-timeout` stands in for it here.
#![no_main]

use libfuzzer_sys::fuzz_target;
use vault_core::pdf::helper::serve;
use vault_core::pdf::protocol::{Line, parse};

fuzz_target!(|data: &[u8]| {
    let mut out = Vec::new();
    if serve(data, 1, &mut out, &|| false).is_err() {
        return;
    }
    let lines: Vec<Line> = out
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| parse(l).unwrap_or_else(|| panic!("a line the parent can't read")))
        .collect();
    assert!(matches!(
        lines.last(),
        Some(Line::Done { .. } | Line::Encrypted | Line::Unreadable)
    ));
});
