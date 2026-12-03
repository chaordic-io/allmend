// SPDX-License-Identifier: AGPL-3.0-or-later
//! Saved views made through the session (R-3.10.23; "Save as view", R-3.6.55): the file and its
//! layout, the refusals, and one undoable change by the actor that made it.

use proptest::prelude::*;

use super::*;

fn view(name: &str, query: &str) -> Op {
    Op::CreateView {
        name: name.into(),
        query: query.into(),
    }
}

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

#[test]
fn r_3_10_23_create_view_writes_the_heading_and_a_query_block() {
    // R-3.10.23: `<views folder>/<name>.md` laid out as `allmend init` writes its views
    // (templates.rs TODAY_MD): `# <name>` as typed, a blank line, the query block, a newline.
    let (mut s, _) = session(&[]);
    let before = s.list_views().len();
    let r = s
        .apply_ops(
            &[view("Invoices: open", "invoice #work due:this-week")],
            &APP,
        )
        .unwrap();
    assert_eq!(r.created, Some(vp("views/Invoices- open.md")));
    assert_eq!(r.changes.len(), 1);
    assert_eq!(
        text(&s, "views/Invoices- open.md"),
        "# Invoices: open\n\n```query\ninvoice #work due:this-week\n```\n"
    );
    // It is a view like the others: listed, its query block parsed.
    let views = s.list_views();
    assert_eq!(views.len(), before + 1);
    assert!(views.iter().any(|v| v.title == "Invoices: open"));
    let doc = s.read_note(&vp("views/Invoices- open.md")).unwrap();
    assert_eq!(
        doc.parsed.query_blocks[0].query,
        "invoice #work due:this-week\n"
    );
    let record = s.vault().history().get(&r.changes[0]).unwrap().unwrap();
    assert_eq!(record.actor, APP);
    // One change, undoable.
    s.undo(r.change.unwrap().as_str(), &APP).unwrap();
    assert!(s.read_note(&vp("views/Invoices- open.md")).is_err());
    assert_eq!(s.list_views().len(), before);
}

#[test]
fn r_3_10_23_a_multi_line_query_keeps_its_lines_and_parameters() {
    let (mut s, _) = session(&[]);
    let r = s
        .apply_ops(&[view("Work", "#work is:open\r\nsort: due\n\n\n")], &APP)
        .unwrap();
    let path = r.created.unwrap();
    assert_eq!(
        text(&s, path.as_str()),
        "# Work\n\n```query\n#work is:open\nsort: due\n```\n"
    );
}

#[test]
fn r_3_10_23_refuses_a_bad_query_a_taken_name_and_no_name() {
    let (mut s, fs) = session(&[]);
    let files = fs.list().unwrap().files.len();
    // A query the language refuses: `invalid` with the parser's message, nothing written.
    let e = s.apply_ops(&[view("Bad", "due:")], &APP).unwrap_err();
    assert_eq!(e.code, "invalid");
    assert_eq!(e.field, Some("query"));
    assert!(e.message.contains("query.missing_value"), "{}", e.message);
    // `views/Today.md` exists (init): any spelling of its file name is `conflict`.
    for taken in ["Today", "TODAY", "today"] {
        assert_eq!(
            s.apply_ops(&[view(taken, "is:open")], &APP)
                .unwrap_err()
                .code,
            "conflict",
            "{taken}"
        );
    }
    for blank in ["", "  ", "two\nlines"] {
        let e = s.apply_ops(&[view(blank, "is:open")], &APP).unwrap_err();
        assert_eq!((e.code, e.field), ("invalid", Some("name")), "{blank:?}");
    }
    assert_eq!(fs.list().unwrap().files.len(), files);
}

#[test]
fn r_3_10_23_a_query_with_backticks_cannot_close_its_block() {
    // A phrase holding a fence-like run: the block's fence is longer, so the query stays whole.
    let (mut s, _) = session(&[]);
    let query = "\"```\" is:open";
    let r = s.apply_ops(&[view("Ticks", query)], &APP).unwrap();
    let doc = s.read_note(&r.created.unwrap()).unwrap();
    assert!(
        doc.text.starts_with("# Ticks\n\n````query\n"),
        "{}",
        doc.text
    );
    assert_eq!(doc.parsed.query_blocks.len(), 1);
    assert_eq!(
        crate::query::parse(&doc.parsed.query_blocks[0].query),
        crate::query::parse(query)
    );
}

proptest! {
    #[test]
    fn r_3_10_23_the_written_view_parses_back_to_the_same_query(
        parts in prop::collection::vec(
            prop::sample::select(vec![
                "invoice", "#work", "is:open", "due:<=today", "\"a b\"", "\"```\"", "-#x",
                "(", ")", "or", "\n", "\nsort: due\n", "\ngroup: project\n", "p:1", "`",
                "\r\n", "  ",
            ]),
            0..8,
        ),
        name in "[A-Za-z0-9äöüéß ,.!?()-]{1,20}",
    ) {
        // Whatever query parses, the written file's query block parses to the same query.
        let query = parts.join(" ");
        prop_assume!(crate::query::parse(&query).is_ok());
        prop_assume!(!name.trim().is_empty());
        let (mut s, _) = session(&[]);
        match s.apply_ops(&[view(&name, &query)], &APP) {
            Ok(r) => {
                let doc = s.read_note(&r.created.unwrap()).unwrap();
                prop_assert_eq!(doc.parsed.query_blocks.len(), 1, "{}", doc.text);
                prop_assert_eq!(
                    crate::query::parse(&doc.parsed.query_blocks[0].query),
                    crate::query::parse(&query)
                );
                prop_assert_eq!(doc.parsed.title, name.trim());
            }
            // A name that makes the file name of an existing view (`Today`, …).
            Err(e) => prop_assert_eq!(e.code, "conflict"),
        }
    }
}
