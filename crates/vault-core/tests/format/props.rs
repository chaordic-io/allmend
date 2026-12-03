// SPDX-License-Identifier: AGPL-3.0-or-later
//! Property tests of the format layer. Each property names the rules it pins.

use std::fmt::Write as _;

use proptest::prelude::*;
use unicode_normalization::is_nfc;

use vault_core::format::{
    BlockKind, ParsedNote, TaskLine, add_token_in_line, parse_task_line, remove_token_in_line,
    render_task_line, set_status_in_line, set_token_in_line,
};
use vault_core::ids::{SeededIdGen, find_duplicate_ids, plan_id_repairs};
use vault_core::model::{DateValue, KnownKey, Span, TaskStatus, Token};
use vault_core::paths::VaultPath;

fn path() -> VaultPath {
    VaultPath::new("prop.md").unwrap()
}

// ---------- generators ----------

fn word() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[a-zA-Z0-9]{1,8}",
        1 => "[äöüßéè日本🎉]{1,3}",
        1 => Just("#tag".to_owned()),
        1 => Just("#a/b".to_owned()),
        1 => Just("[[Link]]".to_owned()),
        1 => Just("[[@t-8f2k]]".to_owned()),
        1 => Just("[[Note#H]]".to_owned()),
        1 => Just("`code @p(high)`".to_owned()),
        1 => Just("[md](x.md)".to_owned()),
        1 => Just("x@y.z".to_owned()),
        1 => Just("\\#esc".to_owned()),
    ]
}

fn known_token() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("@due(2026-11-28)".to_owned()),
        Just("@start(2026-12-01T09:30)".to_owned()),
        Just("@remind(2026-11-28T09:00+01:00)".to_owned()),
        Just("@every(month on 1)".to_owned()),
        Just("@p(high)".to_owned()),
        Just("@p(medium)".to_owned()),
        Just("@p(low)".to_owned()),
        Just("@p(1)".to_owned()),
        Just("@status(In progress)".to_owned()),
        Just("@status(Blocked)".to_owned()),
        Just("@status(on hold (client))".to_owned()),
        Just("@est(1h30m)".to_owned()),
        Just("@assign(sam)".to_owned()),
        Just("@project(web)".to_owned()),
        Just("@done(2026-11-25)".to_owned()),
        Just("@prev(t-3m9a)".to_owned()),
        "@blocked-by\\(t-[a-d]{4}\\)",
        Just("@blocked-by( t-3m9a )".to_owned()),
        Just("@blocked-by(nope)".to_owned()),
        "@id\\(t-[a-d]{4}\\)",
    ]
}

fn unknown_token() -> impl Strategy<Value = String> {
    prop_oneof![
        "@(energy|ctx|zz)\\([a-z ]{0,6}\\)",
        "@(waiting|later)",
        Just("@nested(a (b) c)".to_owned()),
    ]
}

fn task_line() -> impl Strategy<Value = String> {
    let piece = prop_oneof![4 => word(), 2 => known_token(), 2 => unknown_token()];
    (
        prop_oneof![Just(""), Just("  "), Just("    "), Just("\t")],
        prop_oneof![Just("-"), Just("*"), Just("+"), Just("1."), Just("2)")],
        prop_oneof![Just(' '), Just('x'), Just('X'), Just('-')],
        prop::collection::vec(piece, 0..8),
        prop_oneof![Just(""), Just(" "), Just("  ")],
    )
        .prop_map(|(indent, marker, c, pieces, trail)| {
            let mut s = format!("{indent}{marker} [{c}]");
            for p in pieces {
                s.push(' ');
                s.push_str(&p);
            }
            s.push_str(trail);
            s
        })
}

fn words() -> impl Strategy<Value = String> {
    prop::collection::vec(word(), 0..6).prop_map(|w| w.join(" "))
}

fn md_line() -> impl Strategy<Value = String> {
    prop_oneof![
        6 => task_line(),
        2 => words(),
        1 => words().prop_map(|w| format!("# {w}")),
        1 => words().prop_map(|w| format!("## {w}")),
        2 => words().prop_map(|w| format!("- {w}")),
        2 => words().prop_map(|w| format!("  {w}")),
        1 => words().prop_map(|w| format!("> {w}")),
        1 => words().prop_map(|w| format!("    {w}")),
        1 => Just("```".to_owned()),
        1 => Just("```query".to_owned()),
        1 => Just("---".to_owned()),
        1 => Just("id: n-abcd".to_owned()),
        2 => Just(String::new()),
        3 => table_line(),
    ]
}

/// A table cell's text: words, text that looks like a task, escaped pipes, code with a pipe.
fn cell() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => words(),
        1 => Just("- [ ] looks like a task".to_owned()),
        1 => Just("[x] done?".to_owned()),
        1 => Just("a \\| b".to_owned()),
        1 => Just("`c\\|d`".to_owned()),
        1 => Just("`e|f`".to_owned()),
        1 => Just("**g**".to_owned()),
        1 => Just("\\\\|".to_owned()),
        1 => Just(String::new()),
    ]
}

/// A table row (with or without its outer pipes), a delimiter row, or a row in a quote.
fn table_line() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => (prop::collection::vec(cell(), 1..4), any::<bool>()).prop_map(|(cells, outer)| {
            let row = cells.join(" | ");
            if outer { format!("| {row} |") } else { row }
        }),
        2 => prop::collection::vec(prop::sample::select(vec!["---", ":--", "--:", ":-:", "-"]), 1..4)
            .prop_map(|d| format!("|{}|", d.join("|"))),
        1 => Just("-|-".to_owned()),
        1 => Just("> | q | r |".to_owned()),
        1 => Just("> |---|---|".to_owned()),
    ]
}

/// Markdown-like notes, each line ending in LF, CRLF or (last line only) nothing.
fn note_text() -> impl Strategy<Value = String> {
    (
        prop::collection::vec((md_line(), any::<bool>()), 0..24),
        any::<bool>(),
    )
        .prop_map(|(lines, last_nl)| {
            let n = lines.len();
            let mut s = String::new();
            for (i, (line, crlf)) in lines.into_iter().enumerate() {
                s.push_str(&line);
                if i + 1 < n || last_nl {
                    s.push_str(if crlf { "\r\n" } else { "\n" });
                }
            }
            s
        })
}

/// Noisy input: the characters that matter to the parser, in any order.
fn noise() -> impl Strategy<Value = String> {
    "[-#@\\[\\]()`>*+!:|\\\\ \t\r\nx1é日\u{FEFF}.]{0,200}"
}

// ---------- invariants ----------

fn check_span(src: &str, s: Span, what: &str) {
    assert!(
        s.start <= s.end && s.end <= src.len(),
        "{what} {s:?} out of bounds"
    );
    assert!(
        src.is_char_boundary(s.start) && src.is_char_boundary(s.end),
        "{what} {s:?} splits a char"
    );
}

/// Every span is valid, the lines tile the text, and every task line reads back the same.
fn check_invariants(note: &ParsedNote) {
    let src = note.source();
    let tiled: String = note.lines().iter().map(|l| &src[l.start..l.end]).collect();
    // A leading byte order mark is not part of the first line (R-3.1.4,
    // docs/decisions/2026-11-27-a-leading-byte-order-mark-is-invisible.md): the lines tile the
    // rest of the text.
    assert_eq!(tiled, src.strip_prefix('\u{FEFF}').unwrap_or(src));
    for l in note.lines() {
        assert!(!src[l.start..l.content_end].contains(['\n', '\r']));
    }
    for (index, t) in note.tasks.iter().enumerate() {
        check_span(src, t.location.line_span, "task line");
        check_span(src, t.location.span, "task subtree");
        assert!(t.location.span.contains(t.location.line_span));
        let line = &src[t.location.line_span.range()];
        let parsed = parse_task_line(line).expect("a task's line parses as a task line");
        assert_eq!(parsed.status, t.status);
        assert_eq!(parsed.title, t.title);
        assert_eq!(parsed.tokens.len(), t.tokens.len());
        for (rel, abs) in parsed.tokens.iter().zip(&t.tokens) {
            check_span(src, abs.span, "token");
            assert_eq!(abs.span, rel.span.shift(t.location.line_span.start));
            assert_eq!(&src[abs.span.range()], abs.text());
        }
        for d in &t.description {
            check_span(src, d.span, "description");
            assert!(t.location.span.contains(d.span));
        }
        if let Some(p) = t.parent {
            assert!(note.tasks[p].subtasks.contains(&index));
        }
    }
    for l in &note.links {
        check_span(src, l.span, "link");
    }
    for g in &note.tags {
        check_span(src, g.span, "tag");
        assert_eq!(&src[g.span.range()], format!("#{}", g.tag));
    }
    for h in &note.headings {
        check_span(src, h.span, "heading");
    }
    for c in &note.code_blocks {
        check_span(src, c.span, "code block");
        check_span(src, c.content_span, "code content");
    }
    // R-3.1.69: a table's rows are whole lines inside it, each with one cell per column, every
    // cell inside its row's line; no task's line is in a table; escapes are backslashes in cells.
    for b in &note.blocks {
        check_span(src, b.span, "block");
        assert_eq!(b.table.is_some(), b.kind == BlockKind::Table);
        let Some(t) = &b.table else { continue };
        assert_ne!(t.rows.len(), 0);
        for r in &t.rows {
            check_span(src, r.span, "table row");
            assert!(b.span.contains(r.span), "{r:?} in {b:?}");
            let l = note.lines()[r.line as usize - 1];
            assert_eq!((l.start, l.content_end), (r.span.start, r.span.end));
            assert_eq!(r.cells.len(), t.alignments.len());
            for c in &r.cells {
                check_span(src, *c, "table cell");
                assert!(r.span.contains(*c), "{c:?} in {r:?}");
                let text = &src[c.range()];
                assert_eq!(text, text.trim_matches([' ', '\t']));
            }
        }
        for e in &t.escapes {
            assert!(matches!(&src[e.range()], "\\" | "\\\\"));
            assert!(
                t.rows
                    .iter()
                    .any(|r| r.cells.iter().any(|c| c.contains(*e)))
            );
        }
        for task in &note.tasks {
            let line = task.location.line_span;
            assert!(
                !(b.span.start <= line.start && line.start < b.span.end),
                "task {line:?} in {b:?}"
            );
        }
    }
    if let Some(f) = &note.frontmatter {
        check_span(src, f.span, "frontmatter");
        check_span(src, f.yaml_span, "yaml");
    }
}

fn unknown_tokens(line: &str) -> Vec<(String, Option<String>)> {
    parse_task_line(line)
        .unwrap()
        .tokens
        .into_iter()
        .filter(|t| t.known().is_none())
        .map(|t| (t.key, t.value))
        .collect()
}

#[derive(Debug, Clone)]
enum Op {
    Set(KnownKey, Option<String>),
    Add(KnownKey, String),
    Remove(KnownKey),
    Status(TaskStatus),
}

fn op() -> impl Strategy<Value = Op> {
    let key = prop::sample::select(KnownKey::ALL.to_vec());
    let value = "[a-z0-9 :+-]{0,10}";
    prop_oneof![
        (key.clone(), prop::option::of(value)).prop_map(|(k, v)| Op::Set(k, v)),
        (key.clone(), value).prop_map(|(k, v)| Op::Add(k, v)),
        key.prop_map(Op::Remove),
        prop::sample::select(vec![
            TaskStatus::Open,
            TaskStatus::Done,
            TaskStatus::Cancelled
        ])
        .prop_map(Op::Status),
    ]
}

fn title_words() -> impl Strategy<Value = String> {
    let word = prop_oneof![5 => "[a-zA-Z0-9äé#/.,!?:-]{1,6}", 1 => Just("[[Link]]".to_owned())];
    prop::collection::vec(word, 0..5).prop_map(|w| w.join(" "))
}

fn token_value() -> impl Strategy<Value = Token> {
    let key = prop_oneof![
        prop::sample::select(KnownKey::ALL.to_vec()).prop_map(|k| k.as_str().to_owned()),
        "(energy|ctx|zz|x-y_z)",
    ];
    (
        key,
        prop::option::of("[a-z0-9 :+()-]{0,8}".prop_filter("balanced", |v| {
            let mut d = 0i32;
            v.chars().all(|c| {
                d += match c {
                    '(' => 1,
                    ')' => -1,
                    _ => 0,
                };
                d >= 0
            }) && d == 0
        })),
    )
        .prop_map(|(key, value)| Token {
            key,
            value,
            span: Span::default(),
        })
}

/// Frontmatter YAML from mapping lines, block scalars with blank lines, lists, comments and
/// flow mappings.
fn frontmatter_yaml() -> impl Strategy<Value = String> {
    let entry = prop_oneof![
        ("[a-c]", "[a-z0-9]{1,5}").prop_map(|(k, v)| format!("{k}: {v}\n")),
        ("[a-c]", "[a-z]{1,4}", "[a-z]{1,4}")
            .prop_map(|(k, a, b)| format!("{k}: |\n  {a}\n\n  {b}\n")),
        ("[a-c]", "[a-z]{1,4}", "[a-z]{1,4}")
            .prop_map(|(k, a, b)| format!("{k}:\n- {a}\n\n  - {b}\n")),
        "[a-z]{1,5}".prop_map(|c| format!("# {c}\n")),
        Just("\n".to_owned()),
        ("[a-c]", "[a-z]{1,4}").prop_map(|(k, v)| format!("{{{k}: {v}}}\n")),
    ];
    prop::collection::vec(entry, 0..6).prop_map(|e| e.concat())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// R-3.1.31: a field edit either is refused or leaves valid YAML in which the field reads
    /// back and every other field is unchanged.
    #[test]
    fn r_3_1_31_frontmatter_edits_keep_other_fields(
        yaml in frontmatter_yaml(),
        key in "[a-d]",
        value in "[a-z ]{0,6}",
        crlf in any::<bool>(),
    ) {
        let mut text = format!("---\n{yaml}---\nbody\n");
        if crlf {
            text = text.replace('\n', "\r\n");
        }
        let note = ParsedNote::parse(path(), &text);
        let Some(before) = note.frontmatter.clone() else { return Ok(()) };
        if before.error.is_some() {
            return Ok(());
        }
        if let Ok(edit) = note.set_frontmatter_field(&key, &value) {
            let after = ParsedNote::parse(path(), note.apply(&[edit]).unwrap());
            let fm = after.frontmatter.unwrap();
            prop_assert!(fm.error.is_none());
            prop_assert_eq!(fm.fields.get(&key).and_then(|v| v.as_str()), Some(value.as_str()));
            for (k, v) in &before.fields {
                if k != &key {
                    prop_assert_eq!(fm.fields.get(k), Some(v));
                }
            }
        }
    }


    /// R-3.1.70, R-3.1.25, R-3.1.26: a task line with any number of `@blocked-by` tokens among
    /// others parses and writes back byte for byte, reads its blockers as the set of values
    /// written (trimmed, each once, in order), and its canonical form keeps them in that order.
    #[test]
    fn r_3_1_70_blocked_by_round_trips(
        line in task_line(),
        ids in prop::collection::vec("t-[a-c]{4}", 0..5),
    ) {
        // At the top level: four spaces or a tab at a note's start is an indented code block.
        let mut text = line.trim().to_owned();
        for id in &ids {
            text.push_str(" @blocked-by(");
            text.push_str(id);
            text.push(')');
        }
        let note = ParsedNote::parse(path(), format!("{text}\n"));
        prop_assert_eq!(note.apply(&[]).unwrap(), format!("{text}\n"));
        let task = &note.tasks[0];
        let mut want: Vec<String> = Vec::new();
        for v in task.tokens_with("blocked-by").filter_map(|t| t.value.as_deref().map(str::trim)) {
            if !v.is_empty() && !want.iter().any(|w| w == v) {
                want.push(v.to_owned());
            }
        }
        for id in &ids {
            prop_assert!(want.contains(id));
        }
        prop_assert_eq!(task.blocked_by(), want.iter().map(String::as_str).collect::<Vec<_>>());
        let parsed = parse_task_line(&text).unwrap();
        let rendered = render_task_line(&parsed);
        let again = parse_task_line(&rendered).unwrap();
        let blockers = |l: &TaskLine| -> Vec<Option<String>> {
            l.tokens.iter().filter(|t| t.key == "blocked-by").map(|t| t.value.clone()).collect()
        };
        prop_assert_eq!(blockers(&again), blockers(&parsed));
        prop_assert_eq!(render_task_line(&again), rendered);
    }

    /// R-3.1.25, R-3.1.4: parsing then applying no edits gives back the same bytes, for
    /// generated markdown with LF and CRLF and unicode; all spans are valid.
    #[test]
    fn r_3_1_25_parse_then_no_edits_is_identity(text in note_text()) {
        // R-3.1.25
        let note = ParsedNote::parse(path(), text.clone());
        prop_assert_eq!(note.apply(&[]).unwrap(), text);
        check_invariants(&note);
    }

    /// R-3.1.69, R-3.1.25: a generated pipe table (rows of any length, cells that look like
    /// tasks, escaped pipes, CRLF, no line break at the end) parses as one table block that
    /// writes back byte for byte, with one row per line and no task.
    #[test]
    fn r_3_1_69_tables_parse_whole_and_round_trip(
        cols in 1usize..4,
        header in prop::collection::vec("[a-z]{1,5}", 3),
        body in prop::collection::vec(prop::collection::vec(cell(), 0..5), 0..5),
        crlf in any::<bool>(),
        last_nl in any::<bool>(),
        before in prop::sample::select(vec!["", "# H\n\n", "para\n"]),
    ) {
        let eol = if crlf { "\r\n" } else { "\n" };
        let mut lines = vec![format!("| {} |", header[..cols].join(" | ")), format!("|{}|", vec!["---"; cols].join("|"))];
        // A body row always starts with a pipe here, so no row reads as a list item.
        lines.extend(body.iter().map(|cells| format!("| {} |", cells.join(" | "))));
        let mut text = before.replace('\n', eol);
        text.push_str(&lines.join(eol));
        if last_nl {
            text.push_str(eol);
        }
        let note = ParsedNote::parse(path(), text.clone());
        prop_assert_eq!(note.apply(&[]).unwrap(), text.clone());
        check_invariants(&note);
        let tables: Vec<_> = note.blocks.iter().filter_map(|b| b.table.as_ref().map(|t| (b, t))).collect();
        prop_assert_eq!(tables.len(), 1, "{:?}", text);
        let (block, table) = tables[0];
        prop_assert_eq!(table.alignments.len(), cols);
        prop_assert_eq!(table.rows.len(), 1 + body.len());
        prop_assert_eq!(&text[block.span.range()], &text[before.replace('\n', eol).len()..]);
        prop_assert!(note.tasks.is_empty());
    }

    /// R-3.1.25: the parser never panics, on any input, and its spans stay valid.
    #[test]
    fn r_3_1_25_parser_never_panics_on_arbitrary_input(text in prop_oneof![any::<String>(), noise()]) {
        // R-3.1.25
        let note = ParsedNote::parse(path(), text.clone());
        prop_assert_eq!(note.source(), text.as_str());
        check_invariants(&note);
        let _ = serde_json::to_string(&note).unwrap();
    }

    /// R-3.1.27: setting a token on one task changes only that task's line, and it reads back.
    #[test]
    fn r_3_1_27_set_token_changes_only_that_tasks_line(
        text in note_text(),
        pick in any::<prop::sample::Index>(),
        key in prop::sample::select(vec!["status", "due", "p", "remind", "id", "energy", "zz"]),
        value in "[a-z0-9:+-]{1,10}",
    ) {
        let note = ParsedNote::parse(path(), text.clone());
        prop_assume!(!note.tasks.is_empty());
        let i = pick.index(note.tasks.len());
        let line = note.tasks[i].location.line_span;
        let edit = note.set_task_token(i, key, Some(&value)).unwrap();
        prop_assert_eq!(edit.range, line);
        let new = note.apply(&[edit]).unwrap();
        prop_assert_eq!(&new[..line.start], &text[..line.start]);
        prop_assert!(new.ends_with(&text[line.end..]));
        let new_line = &new[line.start..new.len() - (text.len() - line.end)];
        prop_assert!(!new_line.contains(['\n', '\r']));
        let parsed = parse_task_line(new_line).unwrap();
        let values: Vec<_> = parsed.tokens.iter().filter(|t| t.key == key).map(|t| t.value.clone()).collect();
        prop_assert_eq!(values, vec![Some(value)]);
        let before = unknown_tokens(&text[line.range()]).into_iter().filter(|(k, _)| k != key).collect::<Vec<_>>();
        let after = unknown_tokens(new_line).into_iter().filter(|(k, _)| k != key).collect::<Vec<_>>();
        prop_assert_eq!(before, after);
        let reparsed = ParsedNote::parse(path(), new);
        prop_assert_eq!(reparsed.tasks.len(), note.tasks.len());
        for (j, (a, b)) in note.tasks.iter().zip(&reparsed.tasks).enumerate() {
            if j != i {
                prop_assert_eq!(&a.title, &b.title);
                prop_assert_eq!(a.status, b.status);
            }
        }
    }

    /// R-3.1.16, R-3.1.27: unknown tokens survive any sequence of token and status edits, in
    /// their original order.
    #[test]
    fn r_3_1_16_unknown_tokens_survive_token_edits(line in task_line(), ops in prop::collection::vec(op(), 1..8)) {
        // R-3.1.16
        let unknown = unknown_tokens(&line);
        let mut current = line;
        for op in ops {
            let next = match &op {
                Op::Set(k, v) => set_token_in_line(&current, k.as_str(), v.as_deref()),
                Op::Add(k, v) => add_token_in_line(&current, k.as_str(), Some(v)),
                Op::Remove(k) => remove_token_in_line(&current, k.as_str()),
                Op::Status(s) => set_status_in_line(&current, *s),
            };
            if let Ok(next) = next {
                current = next;
            }
            prop_assert_eq!(&unknown_tokens(&current), &unknown, "after {:?}: {}", op, current);
        }
    }

    /// R-3.1.26: rendering then parsing a task line gives back its parts with the tokens in
    /// canonical order, and rendering is idempotent.
    #[test]
    fn r_3_1_26_render_parse_round_trip(
        indent in prop_oneof![Just(""), Just("  "), Just("\t")],
        marker in prop_oneof![Just("-"), Just("*"), Just("+"), Just("10."), Just("3)")],
        status in prop::sample::select(vec![TaskStatus::Open, TaskStatus::Done, TaskStatus::Cancelled]),
        title in title_words(),
        tokens in prop::collection::vec(token_value(), 0..6),
    ) {
        let line = TaskLine { indent: indent.to_owned(), marker: marker.to_owned(), status, title: title.clone(), tokens: tokens.clone(), checkbox: 0 };
        let rendered = render_task_line(&line);
        let parsed = parse_task_line(&rendered).unwrap();
        prop_assert_eq!(&parsed.indent, indent);
        prop_assert_eq!(&parsed.marker, marker);
        prop_assert_eq!(parsed.status, status);
        prop_assert_eq!(&parsed.title, &title);
        let mut canonical = tokens;
        canonical.sort_by_key(Token::rank);
        let got: Vec<_> = parsed.tokens.iter().map(|t| (t.key.clone(), t.value.clone())).collect();
        let want: Vec<_> = canonical.into_iter().map(|t| (t.key, t.value)).collect();
        prop_assert_eq!(got, want);
        prop_assert_eq!(render_task_line(&parsed), rendered);
    }

    /// R-3.1.30: duplicate-id repair leaves no duplicates, changes only id tokens and id lines,
    /// and planning again yields nothing.
    #[test]
    fn r_3_1_30_id_repair_is_idempotent(
        notes in prop::collection::vec(
            (
                prop::option::of(prop::sample::select(vec!["n-aaaa", "n-bbbb"])),
                prop::collection::vec(prop::option::of(prop::sample::select(vec!["t-aaaa", "t-bbbb", "t-cccc"])), 0..6),
                any::<bool>(),
            ),
            1..6,
        ),
        seed in any::<u64>(),
    ) {
        let parsed: Vec<ParsedNote> = notes
            .iter()
            .enumerate()
            .map(|(i, (note_id, tasks, crlf))| {
                let nl = if *crlf { "\r\n" } else { "\n" };
                let mut s = String::new();
                if let Some(id) = note_id {
                    write!(s, "---{nl}id: {id}{nl}title: x{nl}---{nl}").unwrap();
                }
                for (j, id) in tasks.iter().enumerate() {
                    write!(s, "- [ ] Task {j} @p(high)").unwrap();
                    if let Some(id) = id {
                        write!(s, " @id({id})").unwrap();
                    }
                    s.push_str(" @zz(keep)");
                    s.push_str(nl);
                }
                ParsedNote::parse(VaultPath::new(&format!("n{}.md", notes.len() - i)).unwrap(), s)
            })
            .collect();
        let mut id_gen = SeededIdGen::new(seed);
        let repairs = plan_id_repairs(&parsed, &mut id_gen).unwrap();
        let repaired: Vec<ParsedNote> = parsed
            .iter()
            .map(|n| {
                let text = match repairs.iter().find(|r| r.path == n.path) {
                    Some(r) => n.apply(&r.edits).unwrap(),
                    None => n.source().to_owned(),
                };
                let old: Vec<&str> = n.source().split('\n').collect();
                let new: Vec<&str> = text.split('\n').collect();
                assert_eq!(old.len(), new.len());
                for (a, b) in old.iter().zip(&new) {
                    if a != b {
                        assert!(a.contains("@id(") || a.starts_with("id: "), "{a} -> {b}");
                        assert_eq!(a.replace(|c: char| c.is_ascii_alphanumeric(), ""), b.replace(|c: char| c.is_ascii_alphanumeric(), ""));
                    }
                }
                ParsedNote::parse(n.path.clone(), text)
            })
            .collect();
        prop_assert!(find_duplicate_ids(&repaired).is_empty());
        let again = plan_id_repairs(&repaired, &mut id_gen).unwrap();
        prop_assert!(again.is_empty());
    }

    /// R-3.1.1, R-3.1.2: path validation never panics, a valid path is NFC, and validating it
    /// again gives the same path.
    #[test]
    fn r_3_1_2_path_validation_never_panics_and_nfc_is_idempotent(
        s in prop_oneof![any::<String>(), "[a-zA-Z0-9 ./\\\\:*?\"<>|ée\u{0301}-]{0,30}", "(con|nul|aux|com1|lpt¹|a|b\u{0301})(\\.[a-z]{1,3})?(/[a-z]{1,3})?"],
    ) {
        if let Ok(p) = VaultPath::new(&s) {
            prop_assert!(is_nfc(p.as_str()));
            prop_assert_eq!(VaultPath::new(p.as_str()), Ok(p.clone()));
            for seg in p.segments() {
                prop_assert!(!seg.is_empty() && seg != "." && seg != "..");
                prop_assert!(!seg.ends_with(['.', ' ']));
            }
        }
    }

    /// R-3.1.17: every date value prints in vault syntax and parses back to itself.
    #[test]
    fn r_3_1_17_date_values_round_trip(
        y in 1i16..=9999, m in 1i8..=12, d in 1i8..=28, h in 0i8..=23, mi in 0i8..=59,
        kind in 0u8..3, off in -(23 * 60 + 59)..=(23 * 60 + 59i32),
    ) {
        let text = match kind {
            0 => format!("{y:04}-{m:02}-{d:02}"),
            1 => format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}"),
            _ => {
                let sign = if off < 0 { '-' } else { '+' };
                format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}{sign}{:02}:{:02}", off.abs() / 60, off.abs() % 60)
            }
        };
        let v: DateValue = text.parse().unwrap();
        prop_assert_eq!(v.to_string(), text);
    }
}
