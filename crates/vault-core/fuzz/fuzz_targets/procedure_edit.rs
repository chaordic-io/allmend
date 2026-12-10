// SPDX-License-Identifier: AGPL-3.0-or-later
//! The "/" menu's procedure items (R-3.10.53): any text (any frontmatter shape: none, a name, a
//! flow or block list, invalid), any line, any op and name, and no panic; an edit it returns is
//! changes in order and apart, within the text, a selection within the result, and the result
//! still a procedure whose `inputs:` holds an added input.
#![no_main]

use libfuzzer_sys::fuzz_target;
use vault_core::format::ParsedNote;
use vault_core::format::procedure::Procedure;
use vault_core::paths::VaultPath;
use vault_core::session::api::ProcedureOp;
use vault_core::session::edit_procedure;

fuzz_target!(|data: &[u8]| {
    let Some((head, rest)) = data.split_first_chunk::<3>() else {
        return;
    };
    let rest = String::from_utf8_lossy(rest);
    // The note, then after a NUL the name or label.
    let (text, name) = rest.split_once('\0').unwrap_or((&rest, "client"));
    let line = u32::from(head[1]);
    let op = match head[0] % 3 {
        0 => ProcedureOp::Decision {
            question: "Question?".to_owned(),
            yes: name.to_owned(),
            no: "No".to_owned(),
            section: "New section".to_owned(),
        },
        1 => ProcedureOp::Section,
        _ => ProcedureOp::Input {
            name: name.to_owned(),
            column: usize::from(head[2]),
        },
    };
    let Ok(e) = edit_procedure(text, line, &op) else {
        return;
    };
    let mut out = String::new();
    let mut from = 0;
    for c in &e.changes {
        assert!(from <= c.span.start && c.span.start <= c.span.end && c.span.end <= text.len(), "{op:?} on {text:?}: {e:?}");
        out.push_str(&text[from..c.span.start]);
        out.push_str(&c.insert);
        from = c.span.end;
    }
    out.push_str(&text[from..]);
    assert!(e.selection.start <= e.selection.end && out.is_char_boundary(e.selection.start) && out.is_char_boundary(e.selection.end), "{op:?} on {text:?}: {e:?}");
    let note = ParsedNote::parse(VaultPath::new("p.md").expect("a valid path"), out.as_str());
    let p = Procedure::read(&note).unwrap_or_else(|| panic!("{op:?} on {text:?} gave {out:?}"));
    if let ProcedureOp::Input { name, .. } = &op {
        assert!(p.input(name.trim()).is_some(), "{op:?} on {text:?} gave {out:?}");
    }
});
