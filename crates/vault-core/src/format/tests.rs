// SPDX-License-Identifier: AGPL-3.0-or-later
//! Parser unit tests. Each test names the `docs/SPEC.md` 3.1 rules it pins.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use super::*;
use crate::model::{KnownKey, LinkKind};

fn parse(text: &str) -> ParsedNote {
    ParsedNote::parse(VaultPath::new("notes/Plan.md").unwrap(), text)
}

fn titles(n: &ParsedNote) -> Vec<&str> {
    n.tasks.iter().map(|t| t.title.as_str()).collect()
}

#[test]
fn r_3_1_4_crlf_spans_exclude_the_terminator() {
    // R-3.1.4
    let text = "# T\r\n\r\n- [ ] A @p(high)\r\n  desc\r\n";
    let n = parse(text);
    let t = &n.tasks[0];
    assert_eq!(&text[t.location.line_span.range()], "- [ ] A @p(high)");
    assert_eq!(t.priority(), Some(crate::model::Priority::High));
    assert_eq!(t.description[0].text, "desc");
    assert_eq!(
        &text[t.location.span.range()],
        "- [ ] A @p(high)\r\n  desc\r\n"
    );
    assert_eq!(n.title, "T");
    assert_eq!(n.lines().len(), 4);
    assert_eq!(n.line(3).unwrap().start, 7);
    assert!(n.line(0).is_none() && n.line(5).is_none());
}

#[test]
fn r_3_1_5_body_starts_after_frontmatter() {
    // R-3.1.5
    let n = parse("---\ntitle: x\n- [ ] not a task\n---\n- [ ] Real\n");
    assert_eq!(titles(&n), ["Real"]);
    assert!(n.frontmatter.as_ref().unwrap().error.is_some());
    // An unclosed fence is no frontmatter: everything is body (a thematic break, then text).
    let m = parse("---\n- [ ] A\n");
    assert!(m.frontmatter.is_none());
    assert_eq!(titles(&m), ["A"]);
}

#[test]
fn r_3_1_6_note_model_from_frontmatter() {
    // R-3.1.6
    let n = parse(
        "---\nid: n-4k2p9x\ntype: project\nkey: website\nstatus: active\ntags: [work]\ntasks_heading: Todo\n---\n# Website relaunch\n",
    );
    let note = n.note();
    assert_eq!(note.id.as_ref().unwrap().as_str(), "n-4k2p9x");
    assert!(note.is_project());
    assert_eq!(note.key.as_deref(), Some("website"));
    assert_eq!(note.status.as_deref(), Some("active"));
    assert_eq!(note.tags[0].as_str(), "work");
    assert_eq!(note.tasks_heading.as_deref(), Some("Todo"));
    assert_eq!(note.title, "Website relaunch");
    let bare = parse("x").note();
    assert_eq!((bare.id, bare.note_type, bare.tags.len()), (None, None, 0));
}

#[test]
fn r_3_1_7_title_is_first_h1_or_file_stem() {
    // R-3.1.7
    assert_eq!(parse("## Two\n# One\n# Later\n").title, "One");
    assert_eq!(parse("One *em* `code`\n===\n").title, "One em code");
    assert_eq!(parse("## Only h2\n").title, "Plan");
    assert_eq!(parse("#\n").title, "Plan");
    assert_eq!(parse("").title, "Plan");
}

#[test]
fn r_3_1_8_code_blocks_hold_no_tasks_links_or_tags() {
    // R-3.1.8
    let text = "```\n- [ ] fenced [[A]] #a\n```\n\n~~~md\n- [ ] tilde\n~~~\n\n    - [ ] indented [[B]] #b\n\nText `[[C]] #c @x` [[D]]\n";
    let n = parse(text);
    assert_eq!(n.tasks.len(), 0);
    assert_eq!(n.links.len(), 1);
    assert_eq!(n.links[0].target, "D");
    assert_eq!(n.tags.len(), 0);
    assert_eq!(n.code_blocks.len(), 3);
    let c = &n.code_blocks[0];
    assert!(c.fenced && c.info.is_none());
    assert_eq!(&text[c.span.range()], "```\n- [ ] fenced [[A]] #a\n```\n");
    assert_eq!(&text[c.content_span.range()], "- [ ] fenced [[A]] #a\n");
    assert_eq!((c.line, c.last_line), (1, 3));
    assert_eq!(n.code_blocks[1].info.as_deref(), Some("md"));
    let ind = &n.code_blocks[2];
    assert!(!ind.fenced);
    assert_eq!(&text[ind.span.range()], "    - [ ] indented [[B]] #b\n");
    // An empty fenced block has an empty content span after its opening fence.
    let e = parse("```\n```\n");
    assert_eq!(e.code_blocks[0].content_span, Span::new(4, 4));
}

#[test]
fn r_3_6_53_code_is_reported_without_its_lines_container_prefixes() {
    // R-3.6.53: the code as typed, without the indentation, `>` markers or list indentation
    // its second and later lines carry (regression: the UI sliced `content_span`, which
    // includes them).
    let code = |src: &str| parse(src).code_blocks[0].code.clone();
    assert_eq!(code("para\n\n    a\n    b\n"), "a\nb\n");
    assert_eq!(code("> ```py\n> a\n>   b\n> ```\n"), "a\n  b\n");
    assert_eq!(code("- ```\n  x\n  y\n  ```\n"), "x\ny\n");
    // Line breaks read as `\n`, as CommonMark reads them.
    assert_eq!(code("```\r\na\r\nb\r\n```\r\n"), "a\nb\n");
    let top = "```js\nlet a;\n\n  b\n```\n";
    let n = parse(top);
    assert_eq!(
        n.code_blocks[0].code,
        &top[n.code_blocks[0].content_span.range()]
    );
    // A query block's query is its code, so a quoted one reads without its markers.
    assert_eq!(
        parse("> ```query\n> is:open\n> tag:a\n> ```\n").query_blocks[0].query,
        "is:open\ntag:a\n"
    );
}

#[test]
fn r_3_1_9_query_blocks() {
    // R-3.1.9
    let text = "```query\ntag:x due:<7d\n```\n```query sort:due\n```\n```queryx\nno\n```\n";
    let n = parse(text);
    assert_eq!(n.query_blocks.len(), 2);
    let q = &n.query_blocks[0];
    assert_eq!(q.query, "tag:x due:<7d\n");
    assert_eq!(q.line, 1);
    assert_eq!(&text[q.span.range()], "```query\ntag:x due:<7d\n```\n");
    assert_eq!(n.query_blocks[1].query, "");
}

#[test]
fn r_3_1_10_headings_and_heading_path() {
    // R-3.1.10
    let text = "# Project\n- [ ] top\n## Tasks\n- [ ] a\n### Sub #x\n- [ ] b\n## Design\n- [ ] c\n\nSetext\n---\n- [ ] d\n";
    let n = parse(text);
    let paths: Vec<Vec<&str>> = n
        .tasks
        .iter()
        .map(|t| t.location.heading_path.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        paths,
        [
            vec!["Project"],
            vec!["Project", "Tasks"],
            vec!["Project", "Tasks", "Sub #x"],
            vec!["Project", "Design"],
            vec!["Project", "Setext"],
        ]
    );
    let h = &n.headings[2];
    assert_eq!((h.level, h.text.as_str(), h.line), (3, "Sub #x", 5));
    assert_eq!(&text[h.span.range()], "### Sub #x\n");
    assert_eq!(&text[n.headings[4].span.range()], "Setext\n---\n");
    // Without a blank line, "Setext" continues the list item lazily and `---` is a rule.
    let lazy = parse("## Design\n- [ ] c\nSetext\n---\n- [ ] d\n");
    assert_eq!(lazy.tasks[1].location.heading_path, ["Design"]);
    assert_eq!(n.tags[0].tag.as_str(), "x");
}

#[test]
fn r_3_1_11_tasks_in_lists_only_outside_quotes() {
    // R-3.1.11
    let text = "- [ ] a\n* [x] b\n1. [-] c\n- plain\n> - [ ] quoted\n- - [ ] same line\nNot - [ ] inline\n-  [ ] two spaces\n";
    let n = parse(text);
    assert_eq!(titles(&n), ["a", "b", "c", "two spaces"]);
    // "Not - [ ] inline" is a lazy continuation line of the "same line" item.
    assert_eq!(n.list_items.len(), 8);
    assert_eq!(n.list_items[3].task, None);
    assert_eq!(n.list_items[0].task, Some(0));
}

#[test]
fn r_3_1_11_regression_tab_indented_nested_task() {
    // R-3.1.11
    // pulldown-cmark starts this nested item's range at the previous line's newline; the task
    // must still be found on its own line.
    let n = parse("- [y] not a task\n\t- [ ] Tab task\n- a\n    - [ ] four\n");
    assert_eq!(titles(&n), ["Tab task", "four"]);
    assert_eq!(n.tasks[0].location.line, 2);
    assert_eq!(n.list_items[1].line, 2);
    let crlf = parse("- a\r\n\t- [ ] t\r\n");
    assert_eq!(titles(&crlf), ["t"]);
}

#[test]
fn r_3_1_13_tokens_have_absolute_spans() {
    // R-3.1.13
    let text = "intro\n  - [ ] Draft [[Landing page]] #writing @due(2026-11-28) @p(high) @energy(low) @id(t-8f2k)\n";
    let n = parse(text);
    let t = &n.tasks[0];
    assert_eq!(t.title, "Draft [[Landing page]] #writing");
    let got: Vec<_> = t.tokens.iter().map(|k| &text[k.span.range()]).collect();
    assert_eq!(
        got,
        [
            "@due(2026-11-28)",
            "@p(high)",
            "@energy(low)",
            "@id(t-8f2k)"
        ]
    );
    assert_eq!(t.tags[0].as_str(), "writing");
    assert_eq!(t.links[0].target, "Landing page");
    assert_eq!(t.id().unwrap().as_str(), "t-8f2k");
    assert_eq!(t.location.line, 2);
}

#[test]
fn r_3_1_14_tags_and_links_inside_token_values_are_not_body_tags() {
    // R-3.1.14
    let n = parse("- [ ] A @k(x #inner [[L]]) #outer\n");
    let t = &n.tasks[0];
    assert_eq!(
        t.token("k").unwrap().value.as_deref(),
        Some("x #inner [[L]]")
    );
    assert_eq!(
        t.tags
            .iter()
            .map(crate::model::Tag::as_str)
            .collect::<Vec<_>>(),
        ["outer"]
    );
    assert!(t.links.is_empty() && n.links.is_empty());
    assert_eq!(n.tags.len(), 1);
}

#[test]
fn r_3_1_19_structure_parent_and_subtasks() {
    // R-3.1.19
    let text = "- [ ] Plan offsite @due(2026-12-10) @id(t-a1b2)\n  Budget is ~£2k, see [[Offsite 2026]].\n  - [ ] Book venue @id(t-c3d4)\n    - [ ] Call\n  - note\n    - [ ] Under a bullet\n  - [ ] Send invites\n\n- [ ] Next\n";
    let n = parse(text);
    assert_eq!(
        titles(&n),
        [
            "Plan offsite",
            "Book venue",
            "Call",
            "Under a bullet",
            "Send invites",
            "Next"
        ]
    );
    let parents: Vec<_> = n.tasks.iter().map(|t| t.parent).collect();
    assert_eq!(parents, [None, Some(0), Some(1), Some(0), Some(0), None]);
    assert_eq!(n.tasks[0].subtasks, [1, 3, 4]);
    assert_eq!(n.tasks[1].subtasks, [2]);
    let loc = &n.tasks[0].location;
    assert_eq!((loc.line, loc.last_line), (1, 7));
    assert!(text[loc.span.range()].ends_with("  - [ ] Send invites\n"));
    assert_eq!(n.tasks[5].location.line, 9);
    // The task's own links and tags are only those on its line.
    assert_eq!(n.tasks[0].links.len(), 0);
    assert_eq!(n.links[0].target, "Offsite 2026");
}

#[test]
fn r_3_1_20_description_lines() {
    // R-3.1.20
    let text = "- [ ] Plan\n  Budget is ~£2k.\n\n  Second paragraph\n  - [ ] Sub\n    sub description\n  - a bullet\n      deeper\n  after\n";
    let n = parse(text);
    let d: Vec<_> = n.tasks[0]
        .description
        .iter()
        .map(|l| (l.line, l.text.as_str()))
        .collect();
    assert_eq!(
        d,
        [
            (2, "Budget is ~£2k."),
            (4, "Second paragraph"),
            (7, "- a bullet"),
            (8, "    deeper"),
            (9, "after")
        ]
    );
    assert_eq!(n.tasks[1].description[0].text, "sub description");
    assert_eq!(
        &text[n.tasks[0].description[0].span.range()],
        "  Budget is ~£2k."
    );
}

#[test]
fn r_3_1_23_and_r_3_1_24_links_of_every_kind() {
    // R-3.1.23 R-3.1.24
    use LinkSyntax::{Markdown as M, Wiki as W};
    let text = "[[Note]] [[a/b]] [[Note#Head]] [[@t-8f2k]] ![[img.png]] [t](rel/My%20Note.md) [h](n.md#sec) [s](#local) ![alt](pic.png) <https://x.org> [m](mailto:a@b.c) <a@b.c> [r][ref] ![e](https://e.org/i.png) [p](//cdn/x)\n\n[ref]: other.md\n";
    let n = parse(text);
    let got: Vec<_> = n
        .links
        .iter()
        .map(|l| {
            (
                l.kind,
                l.syntax,
                l.target.as_str(),
                l.heading.as_deref(),
                l.text.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (LinkKind::Note, W, "Note", None, None),
            (LinkKind::Note, W, "a/b", None, None),
            (LinkKind::Heading, W, "Note", Some("Head"), None),
            (LinkKind::Task, W, "t-8f2k", None, None),
            (LinkKind::Embed, W, "img.png", None, None),
            (LinkKind::Note, M, "rel/My Note.md", None, Some("t")),
            (LinkKind::Heading, M, "n.md", Some("sec"), Some("h")),
            (LinkKind::Heading, M, "", Some("local"), Some("s")),
            (LinkKind::Embed, M, "pic.png", None, Some("alt")),
            (
                LinkKind::External,
                M,
                "https://x.org",
                None,
                Some("https://x.org")
            ),
            (LinkKind::External, M, "mailto:a@b.c", None, Some("m")),
            (LinkKind::External, M, "a@b.c", None, Some("a@b.c")),
            (LinkKind::Note, M, "other.md", None, Some("r")),
            (
                LinkKind::External,
                M,
                "https://e.org/i.png",
                None,
                Some("e")
            ),
            (LinkKind::External, M, "//cdn/x", None, Some("p")),
        ]
    );
    assert_eq!(n.links[3].task_id().unwrap().as_str(), "t-8f2k");
    assert_eq!(&text[n.links[5].span.range()], "[t](rel/My%20Note.md)");
}

#[test]
fn r_3_1_24_link_text_and_nesting() {
    // R-3.1.24
    let n =
        parse("[a `code` b\nc](x.md) [![img](i.png)](t.md) [bad%ZZ%](p%C3%A9.md) [inv](%FF.md)\n");
    let texts: Vec<_> = n
        .links
        .iter()
        .map(|l| (l.target.as_str(), l.text.as_deref()))
        .collect();
    assert_eq!(
        texts,
        [
            ("x.md", Some("a code b c")),
            ("t.md", Some("img")),
            ("i.png", Some("img")),
            ("pé.md", Some("bad%ZZ%")),
            ("%FF.md", Some("inv")),
        ]
    );
    // An image with a URL is an external link marked as an image; nothing else is (R-3.1.24).
    let n = parse("![remote](https://example.com/a.png) [page](https://example.com) ![[x.png]]\n");
    let images: Vec<_> = n.links.iter().map(|l| (l.kind, l.image)).collect();
    assert_eq!(
        images,
        [
            (LinkKind::External, true),
            (LinkKind::External, false),
            (LinkKind::Embed, false)
        ]
    );
    assert!(serde_json::to_string(&n.links[1]).is_ok_and(|j| !j.contains("image")));
    assert!(
        has_scheme("a+b.c-d:x") && !has_scheme("1a:x") && !has_scheme("a b:x") && !has_scheme("x")
    );
}

#[test]
fn r_3_1_21_tags_in_body() {
    // R-3.1.21
    let n = parse("# H #head\nText #a, #b/c and x#no `#code` \\#esc\n- [ ] T #t\n");
    let tags: Vec<_> = n.tags.iter().map(|t| t.tag.as_str()).collect();
    assert_eq!(tags, ["head", "a", "b/c", "t"]);
    assert_eq!(n.tasks[0].tags[0].as_str(), "t");
}

#[test]
fn r_3_1_27_note_level_token_edits_touch_one_line() {
    // R-3.1.27
    let text = "# T\n- [ ] A @p(medium)\n- [ ] B\n";
    let n = parse(text);
    let e = n
        .set_task_token(1, KnownKey::Due.as_str(), Some("2026-11-28"))
        .unwrap();
    assert_eq!(
        n.apply(&[e]).unwrap(),
        "# T\n- [ ] A @p(medium)\n- [ ] B @due(2026-11-28)\n"
    );
    let e = n.add_task_token(0, "assign", Some("sam")).unwrap();
    assert_eq!(
        n.apply(&[e]).unwrap(),
        "# T\n- [ ] A @p(medium) @assign(sam)\n- [ ] B\n"
    );
    let e = n.remove_task_token(0, "p").unwrap();
    assert_eq!(n.apply(&[e]).unwrap(), "# T\n- [ ] A\n- [ ] B\n");
    let e = n.set_task_status(0, TaskStatus::Done).unwrap();
    assert_eq!(n.apply(&[e]).unwrap(), "# T\n- [x] A @p(medium)\n- [ ] B\n");
    assert_eq!(
        n.set_task_token(9, "p", None),
        Err(FormatError::NoSuchTask(9))
    );
    assert!(matches!(
        n.set_task_token(0, "p", Some("(")),
        Err(FormatError::InvalidValue(_))
    ));
    for e in [
        FormatError::NotATask("x".into()),
        FormatError::InvalidKey("x".into()),
        FormatError::InvalidValue("x".into()),
        FormatError::Unrepresentable("x".into()),
        FormatError::InvalidFrontmatter("x".into()),
        FormatError::NoSuchTask(1),
        FormatError::Edit(EditError::NotCharBoundary { start: 0, end: 1 }),
    ] {
        assert_ne!(e.to_string(), "");
    }
}

#[test]
fn r_3_1_31_frontmatter_field_edits() {
    // R-3.1.31
    // Replace an existing key, keeping its terminator.
    let n = parse("---\r\nid: n-1111\r\ntags:\r\n- a\r\n---\r\nbody\r\n");
    let e = n.set_frontmatter_field("tags", "x y").unwrap();
    assert_eq!(
        n.apply(&[e]).unwrap(),
        "---\r\nid: n-1111\r\ntags: x y\r\n---\r\nbody\r\n"
    );
    // Add a key before the closing fence.
    let n = parse("---\nid: n-1111\n---\nbody\n");
    let e = n.set_frontmatter_field("key", "website").unwrap();
    assert_eq!(
        n.apply(&[e]).unwrap(),
        "---\nid: n-1111\nkey: website\n---\nbody\n"
    );
    // Add a frontmatter block, after a byte order mark if there is one.
    let n = parse("\u{FEFF}# T\n");
    let e = n.set_frontmatter_field("id", "n-2222").unwrap();
    assert_eq!(
        n.apply(&[e]).unwrap(),
        "\u{FEFF}---\nid: n-2222\n---\n# T\n"
    );
    let n = parse("# T\n");
    let e = n.set_frontmatter_field("title", "true").unwrap();
    assert_eq!(n.apply(&[e]).unwrap(), "---\ntitle: \"true\"\n---\n# T\n");
    // Refuse broken YAML and bad keys.
    let n = parse("---\na: [\n---\n");
    assert!(matches!(
        n.set_frontmatter_field("id", "x"),
        Err(FormatError::InvalidFrontmatter(_))
    ));
    assert!(matches!(
        n.set_frontmatter_field("a b", "x"),
        Err(FormatError::InvalidKey(_))
    ));
}

#[test]
fn r_3_1_31_field_edits_keep_block_values_with_gaps_and_refuse_flow_mappings() {
    // R-3.1.31: a key's lines include a blank line inside its value; an edit never turns valid
    // frontmatter into invalid frontmatter or changes other fields.
    let n = parse("---\nz: |\n  a\n\n  b\nid: n-1111\n---\n");
    let e = n.set_frontmatter_field("z", "v").unwrap();
    assert_eq!(n.apply(&[e]).unwrap(), "---\nz: v\nid: n-1111\n---\n");
    let n = parse("---\ntags:\n- a\n\n- b\n---\n");
    let e = n.set_frontmatter_field("tags", "c").unwrap();
    assert_eq!(n.apply(&[e]).unwrap(), "---\ntags: c\n---\n");
    let n = parse("---\n{type: project}\n---\n# P\n");
    assert!(matches!(
        n.set_frontmatter_field("key", "web"),
        Err(FormatError::Unrepresentable(_))
    ));
}

#[test]
fn r_3_1_25_parsed_note_serialises_without_source() {
    // R-3.1.25
    let n = parse("# T\n- [ ] A #x @p(high)\n");
    let v = serde_json::to_value(&n).unwrap();
    assert!(v.get("source").is_none() && v.get("lines").is_none());
    assert_eq!(v["path"], "notes/Plan.md");
    assert_eq!(v["tasks"][0]["status"], "open");
    assert_eq!(v["tasks"][0]["tokens"][0]["key"], "p");
    assert_eq!(n.source(), "# T\n- [ ] A #x @p(high)\n");
}

#[test]
fn helpers_are_total() {
    assert_eq!(percent_decode("%"), "%");
    assert_eq!(percent_decode("%4"), "%4");
    assert_eq!(percent_decode("a%41"), "aA");
    assert_eq!(line_no(usize::MAX), u32::MAX);
    for (lvl, n) in [
        (pulldown_cmark::HeadingLevel::H4, 4),
        (pulldown_cmark::HeadingLevel::H5, 5),
        (pulldown_cmark::HeadingLevel::H6, 6),
    ] {
        assert_eq!(heading_level(lvl), n);
    }
}

#[test]
fn r_3_1_58_marker_spans() {
    // R-3.1.58
    let src = "# Title\n\nSub\n===\n\n  ## Two ##\n\n- [ ] a\n  1. [x] b\n* plain\n12) [-] c\n\n> quote\n> > nested\nlazy\n\n```rust\ncode\n````\n\n~~~\nopen\n";
    let n = parse(src);
    let text = |s: Span| &src[s.range()];
    let h: Vec<&str> = n.headings.iter().map(|h| text(h.marker_span)).collect();
    assert_eq!(h, ["#", "===", "##"]);
    let items: Vec<(&str, Option<&str>)> = n
        .list_items
        .iter()
        .map(|i| (text(i.marker_span), i.checkbox_span.map(text)))
        .collect();
    assert_eq!(
        items,
        [
            ("-", Some("[ ]")),
            ("1.", Some("[x]")),
            ("*", None),
            ("12)", Some("[-]"))
        ]
    );
    let quotes: Vec<usize> = n.quote_markers.iter().map(|s| s.start).collect();
    let q = src.find("> quote").unwrap();
    assert_eq!(quotes, [q, q + 8, q + 10]);
    let fences: Vec<Vec<&str>> = n
        .code_blocks
        .iter()
        .map(|c| c.fence_spans.iter().map(|s| text(*s)).collect())
        .collect();
    assert_eq!(fences, [vec!["```", "````"], vec!["~~~"]]);
    // Regression: a multi-byte character where a quote's column falls on a later line.
    let n = parse(" > a\né\n > > b\n\u{feff}\n");
    assert_eq!(
        n.quote_markers,
        [Span::new(1, 2), Span::new(9, 10), Span::new(11, 12)]
    );
    // Empty fields stay out of the JSON; the always-present spans are in it.
    let v = serde_json::to_value(parse("- a\n")).unwrap();
    assert!(v.get("quote_markers").is_none());
    assert!(v["list_items"][0].get("checkbox_span").is_none());
    assert_eq!(
        v["list_items"][0]["marker_span"],
        serde_json::json!({"start": 0, "end": 1})
    );
    let v = serde_json::to_value(parse("    code\n")).unwrap();
    assert!(v["code_blocks"][0].get("fence_spans").is_none());
}

#[test]
fn r_3_1_4_a_byte_order_mark_is_invisible() {
    // R-3.1.4 (docs/decisions/2026-11-27-a-leading-byte-order-mark-is-invisible.md): the first
    // line's heading or task is read after a leading BOM, as without one.
    let n = parse("\u{FEFF}# Plan\n- [ ] Buy milk\n");
    assert_eq!(n.title, "Plan");
    assert_eq!(n.headings[0].span.start, 3);
    let n = parse("\u{FEFF}- [ ] Buy milk @due(2026-12-01)\n");
    assert_eq!(titles(&n), ["Buy milk"]);
    assert_eq!(
        n.tasks[0].location.line_span,
        Span::new(3, n.source().len() - 1)
    );
    assert_eq!(n.list_items[0].marker_span, Span::new(3, 4));
    // An edit of the first line keeps the BOM.
    let e = n.set_task_status(0, TaskStatus::Done).unwrap();
    assert!(n.apply(&[e]).unwrap().starts_with("\u{FEFF}- [x] Buy milk"));
    // With frontmatter, unchanged: the frontmatter starts after the BOM.
    let n = parse("\u{FEFF}---\nid: n-1111\n---\n# T\n");
    assert_eq!(n.frontmatter.as_ref().unwrap().span.start, 3);
    assert_eq!(n.title, "T");
    // A BOM that is not first is text.
    let n = parse("# A\n\u{FEFF}- [ ] x\n");
    assert_eq!(n.tasks, []);
}

mod marker_props {
    use super::*;
    use proptest::prelude::*;

    const LINES: [&str; 40] = [
        "\u{feff}> é quote",
        "Zürich — café",
        "> 東京 > x",
        "  > ünder",
        "# H",
        "###### H6",
        "  ## Indented ##",
        "Setext",
        "===",
        "---",
        "- [ ] t @p(high)",
        "* [x] done",
        "+ plain",
        "1. [ ] num",
        "10) item",
        "  - [-] nested",
        "\t- [ ] tab",
        "> quote",
        "> > deep",
        "> - [ ] quoted item",
        "> # quoted heading",
        "lazy text",
        "```",
        "~~~~",
        "```query",
        "```stats",
        "show: notes",
        "  ```",
        "> ```",
        "",
        "- > quote in item",
        "#nospace",
        "**bold** and *em* and _u_ and __s__",
        "~~gone~~ ~one~ `code` ``two `ticks``",
        "***both*** **open",
        "- [ ] **task** ~~struck~~ [[~~x~~]] #t",
        "| a | **b** |",
        "|:--|--:|",
        "| - [ ] x | `c\\|d` |",
        "e | f",
    ];

    fn note() -> impl Strategy<Value = String> {
        (
            proptest::collection::vec(proptest::sample::select(&LINES[..]), 0..24),
            any::<bool>(),
        )
            .prop_map(|(lines, crlf)| {
                let eol = if crlf { "\r\n" } else { "\n" };
                lines.iter().flat_map(|l| [*l, eol]).collect()
            })
    }

    fn within(inner: Span, outer: Span) -> bool {
        outer.start <= inner.start && inner.end <= outer.end
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]

        /// R-3.1.58: every marker span lies within its element's line and holds the marker.
        #[test]
        fn r_3_1_58_marker_spans_hold_their_markers(src in note()) {
            // R-3.1.58
            let n = parse(&src);
            let line_of = |at: usize| {
                n.lines().iter().copied().find(|l| l.start <= at && at <= l.content_end).unwrap()
            };
            for h in &n.headings {
                let m = &src[h.marker_span.range()];
                prop_assert!(within(h.marker_span, h.span), "{h:?}");
                let l = line_of(h.marker_span.start);
                prop_assert!(h.marker_span.end <= l.content_end);
                let atx = (1..=6).contains(&m.len()) && m.bytes().all(|b| b == b'#');
                let setext = !m.is_empty()
                    && (m.bytes().all(|b| b == b'=') || m.bytes().all(|b| b == b'-'));
                prop_assert!(atx || setext, "heading marker {m:?} in {src:?}");
                if atx {
                    prop_assert_eq!(usize::from(h.level), m.len());
                }
            }
            for i in &n.list_items {
                prop_assert!(within(i.marker_span, i.line_span), "{i:?} in {src:?}");
                let m = &src[i.marker_span.range()];
                let ok = matches!(m, "-" | "*" | "+")
                    || (m.len() >= 2
                        && m[..m.len() - 1].bytes().all(|b| b.is_ascii_digit())
                        && (m.ends_with('.') || m.ends_with(')')));
                prop_assert!(ok, "list marker {m:?} in {src:?}");
                prop_assert_eq!(i.checkbox_span.is_some(), i.task.is_some());
                if let (Some(c), Some(t)) = (i.checkbox_span, i.task) {
                    prop_assert!(within(c, i.line_span));
                    prop_assert!(c.start > i.marker_span.end);
                    let text = &src[c.range()];
                    prop_assert_eq!(text, format!("[{}]", n.tasks[t].status.marker()).as_str()
                        .replace("[x]", if text == "[X]" { "[X]" } else { "[x]" }));
                }
            }
            for c in &n.code_blocks {
                prop_assert_eq!(c.fence_spans.is_empty(), !c.fenced);
                for (k, f) in c.fence_spans.iter().enumerate() {
                    prop_assert!(within(*f, c.span));
                    let l = line_of(f.start);
                    prop_assert!(f.end <= l.content_end);
                    let m = &src[f.range()];
                    prop_assert!(m.len() >= 3 && (m.bytes().all(|b| b == b'`') || m.bytes().all(|b| b == b'~')), "fence {m:?} in {src:?}");
                    if k == 1 {
                        let open = &src[c.fence_spans[0].range()];
                        prop_assert!(m.len() >= open.len() && m.as_bytes()[0] == open.as_bytes()[0]);
                    }
                }
            }
            for st in &n.inline_styles {
                prop_assert!(within(st.open_span, st.span) && within(st.close_span, st.span));
                prop_assert!(st.open_span.end <= st.close_span.start, "{st:?} in {src:?}");
                prop_assert_eq!(st.open_span.start, st.span.start);
                prop_assert_eq!(st.close_span.end, st.span.end);
                let open = &src[st.open_span.range()];
                let close = &src[st.close_span.range()];
                let ok = match st.kind {
                    InlineKind::Strong => matches!(open, "**" | "__") && open == close,
                    InlineKind::Emphasis => matches!(open, "*" | "_") && open == close,
                    InlineKind::Strikethrough => open == "~~" && close == "~~",
                    InlineKind::Code => !open.is_empty() && open.bytes().all(|b| b == b'`') && open == close,
                };
                prop_assert!(ok, "{st:?} in {src:?}");
            }
            for w in n.quote_markers.windows(2) {
                prop_assert!(w[0].start < w[1].start);
            }
            for q in &n.quote_markers {
                prop_assert_eq!(&src[q.range()], ">");
                let l = line_of(q.start);
                prop_assert!(q.end <= l.content_end);
            }
            // R-3.1.64: every block is line-aligned, in order of its start, and every `>`
            // marker lies in a quote block.
            for w in n.blocks.windows(2) {
                prop_assert!(w[0].span.start <= w[1].span.start, "{:?} in {src:?}", n.blocks);
            }
            let line_no = |at: usize| {
                n.lines().iter().position(|l| l.start <= at && at < l.end).map(|i| i + 1).unwrap()
            };
            for b in &n.blocks {
                prop_assert!(b.span.end <= src.len() && b.line <= b.last_line);
                prop_assert!(b.span.start < b.span.end, "{b:?} in {src:?}");
                prop_assert_eq!(line_of(b.span.start).start, b.span.start);
                // The span ends on a line's end, its terminator included, and its first and
                // last lines are the lines it starts and ends on.
                prop_assert!(n.lines().iter().any(|l| l.end == b.span.end), "{b:?} in {src:?}");
                prop_assert_eq!(line_no(b.span.start), b.line as usize, "{:?} in {:?}", b, src);
                prop_assert_eq!(line_no(b.span.end - 1), b.last_line as usize, "{:?} in {:?}", b, src);
            }
            for q in &n.quote_markers {
                prop_assert!(n.blocks.iter().any(|b| b.kind == BlockKind::Quote && within(*q, b.span)), "{q:?} in {src:?}");
            }
        }
    }
}

#[test]
fn r_3_1_63_inline_styles() {
    use InlineKind as K;
    // R-3.1.63
    let src = "# A **b** ~~c~~\n\n**s** *e* _u_ __t__ ***x*** ~~d~~ ~f~ `c` ``a`b``\n\n```\n**not**\n```\n";
    let n = parse(src);
    let text = |s: Span| &src[s.range()];
    let got: Vec<(InlineKind, &str, &str)> = n
        .inline_styles
        .iter()
        .map(|s| (s.kind, text(s.span), text(s.open_span)))
        .collect();
    assert_eq!(
        got,
        [
            (K::Strong, "**b**", "**"),
            (K::Strikethrough, "~~c~~", "~~"),
            (K::Strong, "**s**", "**"),
            (K::Emphasis, "*e*", "*"),
            (K::Emphasis, "_u_", "_"),
            (K::Strong, "__t__", "__"),
            (K::Emphasis, "***x***", "*"),
            (K::Strong, "**x**", "**"),
            (K::Strikethrough, "~~d~~", "~~"),
            (K::Code, "`c`", "`"),
            (K::Code, "``a`b``", "``"),
        ]
    );
    // The tildes stay in the heading's text, as before strikethrough was parsed.
    assert_eq!(n.headings[0].text, "A b ~~c~~");
    // An unclosed delimiter is no style; nothing in a code block is one.
    assert_eq!(parse("**open and `tick\n").inline_styles, []);
    let n = parse("- [ ] a @note(*x*) *y*\n");
    let styled: Vec<&str> = n
        .inline_styles
        .iter()
        .map(|s| &n.source()[s.span.range()])
        .collect();
    assert_eq!(styled, ["*y*"]);
    // Left out of the JSON when there are none.
    let json = serde_json::to_value(parse("plain\n")).unwrap();
    assert!(json.get("inline_styles").is_none());
    let json = serde_json::to_value(parse("*a*\n")).unwrap();
    assert_eq!(
        json["inline_styles"][0],
        serde_json::json!({"kind": "emphasis", "span": {"start": 0, "end": 3}, "open_span": {"start": 0, "end": 1}, "close_span": {"start": 2, "end": 3}})
    );
}

#[test]
fn r_3_1_63_strikethrough_keeps_links_and_tags_as_they_were() {
    // R-3.1.63, R-3.1.23: a link or tag written with tildes around or in it reads as before.
    let n = parse("[[~~x~~]] ~~[[y]]~~ ~~#tag~~ ~#t2~ [~~a~~](b.md)\n");
    let targets: Vec<&str> = n.links.iter().map(|l| l.target.as_str()).collect();
    assert_eq!(targets, ["~~x~~", "y", "b.md"]);
    assert_eq!(n.links[2].text.as_deref(), Some("~~a~~"));
    // A `#` right after a tilde starts no tag (R-3.1.21), struck through or not.
    assert!(n.tags.is_empty(), "{:?}", n.tags);
}

#[test]
fn r_3_1_14_an_open_bracket_pair_that_is_no_link_hides_no_tokens() {
    // R-3.1.14, R-3.1.23: `[[milk]` is no wiki link, so the token after it counts.
    let n = parse("- [ ] Buy [[milk] @due(2026-11-28) and [[eggs]]\n");
    let t = &n.tasks[0];
    assert!(t.due().is_some());
    assert_eq!(t.title, "Buy [[milk] and [[eggs]]");
    assert_eq!(n.links.len(), 1);
    assert_eq!(n.links[0].target, "eggs");
}

#[test]
fn r_3_1_25_crafted_bracket_and_backtick_runs_parse_in_linear_time() {
    // R-3.1.25: parsing a large hostile note stays fast (it was quadratic).
    let brackets = format!(
        "- [ ] x {}\n{}\n",
        "[".repeat(1 << 20),
        "[[".repeat(1 << 19)
    );
    let mut ticks = String::from("- [ ] x ");
    let mut para = String::new();
    for n in 1..1200 {
        ticks.push_str(&"`".repeat(n));
        ticks.push(' ');
        para.push_str(&"`".repeat(n % 7 + 1));
        para.push_str(" a ");
    }
    for text in [brackets, format!("{ticks}\n\n{para}\n")] {
        let started = std::time::Instant::now();
        let n = parse(&text);
        assert_eq!(n.tasks.len(), 1);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "took {:?}",
            started.elapsed()
        );
    }
}

mod link_text_props {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// R-3.1.23: in every wiki link the first `|` ends the target and the rest, trimmed, is
        /// its text, whose span holds exactly that text; the parse changes nothing (R-3.1.25).
        #[test]
        fn r_3_1_23_link_text_after_the_bar(
            embed in any::<bool>(),
            target in "[a-zA-Zé0-9 ./-]{1,12}",
            heading in proptest::option::of("[a-z ]{1,6}"),
            text in "[a-zA-Zä0-9 |#@!.]{0,12}",
            crlf in any::<bool>(),
        ) {
            prop_assume!(!target.trim().is_empty());
            let open = if embed { "![[" } else { "[[" };
            let heading_part = heading.as_ref().map_or(String::new(), |h| format!("#{h}"));
            let eol = if crlf { "\r\n" } else { "\n" };
            let src = format!("# N{eol}{eol}See {open}{target}{heading_part}|{text}]] end{eol}");
            let n = parse(&src);
            prop_assert_eq!(apply_edits(&src, &[]).unwrap(), src.clone());
            prop_assert_eq!(n.links.len(), 1);
            let l = &n.links[0];
            prop_assert_eq!(l.target.as_str(), target.trim());
            prop_assert_eq!(l.heading.as_deref(), heading.as_deref().map(str::trim));
            let want = Some(text.trim()).filter(|t| !t.is_empty());
            prop_assert_eq!(l.text.as_deref(), want);
            match (l.text.as_deref(), l.text_span) {
                (Some(t), Some(span)) => prop_assert_eq!(&src[span.range()], t),
                (None, None) => {}
                other => prop_assert!(false, "text and span disagree: {:?}", other),
            }
        }
    }
}

#[test]
fn blocks_report_quotes_with_lazy_lines_and_thematic_breaks() {
    // R-3.1.64.
    let src = "intro\n\n> one\nlazy\n> > inner\n\n---\n\n> [!conflict]\n> mine\n";
    let n = parse(src);
    let blocks: Vec<(BlockKind, u32, u32, &str)> = n
        .blocks
        .iter()
        .map(|b| (b.kind, b.line, b.last_line, &src[b.span.range()]))
        .collect();
    assert_eq!(
        blocks,
        [
            (BlockKind::Quote, 3, 5, "> one\nlazy\n> > inner\n"),
            (BlockKind::Quote, 5, 5, "> > inner\n"),
            (BlockKind::Rule, 7, 7, "---\n"),
            (BlockKind::Quote, 9, 10, "> [!conflict]\n> mine\n"),
        ]
    );
    // A setext underline is a heading's, not a break; nothing in a code block is a block.
    let n = parse("Title\n---\n\n```\n> no\n---\n```\n");
    assert!(n.blocks.is_empty(), "{:?}", n.blocks);
    let v = serde_json::to_value(parse("- a\n")).unwrap();
    assert!(v.get("blocks").is_none());
    let v = serde_json::to_value(parse("***\n")).unwrap();
    assert_eq!(v["blocks"][0]["kind"], "rule");
}

/// A table block's lines, alignments and cell texts, for comparing.
type TableView = (u32, u32, Vec<Alignment>, Vec<Vec<String>>);

fn tables(src: &str) -> Vec<TableView> {
    parse(src)
        .blocks
        .iter()
        .filter_map(|b| {
            let t = b.table.as_ref()?;
            assert_eq!(b.kind, BlockKind::Table);
            let rows = t
                .rows
                .iter()
                .map(|r| r.cells.iter().map(|c| src[c.range()].to_owned()).collect())
                .collect();
            Some((b.line, b.last_line, t.alignments.clone(), rows))
        })
        .collect()
}

fn cells(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|r| r.iter().map(|c| (*c).to_owned()).collect())
        .collect()
}

#[test]
fn r_3_1_69_the_gfm_spec_table_examples() {
    use Alignment::{Center, None as N, Right};
    // R-3.1.69: GFM spec 0.29-gfm section 4.10, examples 198 to 205.
    assert_eq!(
        tables("| foo | bar |\n| --- | --- |\n| baz | bim |\n"),
        [(1, 3, vec![N, N], cells(&[&["foo", "bar"], &["baz", "bim"]]))]
    );
    assert_eq!(
        tables("| abc | defghi |\n:-: | -----------:\nbar | baz\n"),
        [(
            1,
            3,
            vec![Center, Right],
            cells(&[&["abc", "defghi"], &["bar", "baz"]])
        )]
    );
    let src = "| f\\|oo  |\n| ------ |\n| b `\\|` az |\n| b **\\|** im |\n";
    assert_eq!(
        tables(src),
        [(
            1,
            4,
            vec![N],
            cells(&[&["f\\|oo"], &["b `\\|` az"], &["b **\\|** im"]])
        )]
    );
    let n = parse(src);
    let escapes = &n.blocks[0].table.as_ref().unwrap().escapes;
    assert_eq!(escapes.len(), 3);
    assert!(escapes.iter().all(|e| &src[e.range()] == "\\"));
    assert!(
        n.inline_styles
            .iter()
            .any(|s| s.kind == InlineKind::Code && &src[s.span.range()] == "`\\|`")
    );
    assert!(
        n.inline_styles
            .iter()
            .any(|s| s.kind == InlineKind::Strong && &src[s.span.range()] == "**\\|**")
    );
    // Broken by another block (a quote), and by a blank line; a line without pipes is a row.
    let src = "| abc | def |\n| --- | --- |\n| bar | baz |\n> bar\n";
    assert_eq!(
        tables(src),
        [(1, 3, vec![N, N], cells(&[&["abc", "def"], &["bar", "baz"]]))]
    );
    assert!(
        parse(src)
            .blocks
            .iter()
            .any(|b| b.kind == BlockKind::Quote && b.line == 4)
    );
    assert_eq!(
        tables("| abc | def |\n| --- | --- |\n| bar | baz |\nbar\n\nbar\n"),
        [(
            1,
            4,
            vec![N, N],
            cells(&[&["abc", "def"], &["bar", "baz"], &["bar", ""]])
        )]
    );
    // The header and delimiter rows must have as many cells.
    assert_eq!(tables("| abc | def |\n| --- |\n| bar |\n"), []);
    // Ragged rows: a missing cell is empty, at the end of its row's line; extra cells are not read.
    let src = "| abc | def |\n| --- | --- |\n| bar |\n| bar | baz | boo |\n";
    assert_eq!(
        tables(src),
        [(
            1,
            4,
            vec![N, N],
            cells(&[&["abc", "def"], &["bar", ""], &["bar", "baz"]])
        )]
    );
    let n = parse(src);
    let row = &n.blocks[0].table.as_ref().unwrap().rows[1];
    assert_eq!(&src[row.span.range()], "| bar |");
    assert_eq!(row.cells[1], Span::new(row.span.end, row.span.end));
    // R-3.1.69: nor are the links and tags in a row's extra cells read; those within its columns are.
    let src = "| a | b |\n| --- | --- |\n| [[In]] #in | b | [[Extra]] #extra |\n";
    let n = parse(src);
    assert_eq!(
        n.links
            .iter()
            .map(|l| l.target.as_str())
            .collect::<Vec<_>>(),
        ["In"]
    );
    assert_eq!(
        n.tags.iter().map(|t| t.tag.as_str()).collect::<Vec<_>>(),
        ["in"]
    );
    // A header only.
    assert_eq!(
        tables("| abc | def |\n| --- | --- |\n"),
        [(1, 2, vec![N, N], cells(&[&["abc", "def"]]))]
    );
}

#[test]
fn r_3_1_69_rows_that_look_like_tasks_are_never_tasks() {
    // R-3.1.69: a table holds no task; a line starting with a list marker is no row.
    // After a table any list item starts a list, as any other block after a leaf block (GFM),
    // where after a paragraph `2.` would have been its lazy text.
    let src = "| a | b |\n|---|---|\n| - [ ] x | y |\n- [ ] real\n\n| - [ ] h | i |\n| --- | --- |\n| [ ] j | - [x] k |\n2. [ ] next\n";
    let n = parse(src);
    assert_eq!(titles(&n), ["real", "next"]);
    assert_eq!(tables(src).len(), 2);
    assert_eq!(
        tables(src)[1].3,
        cells(&[&["- [ ] h", "i"], &["[ ] j", "- [x] k"]])
    );
    // A table on a list item's marker line is not a block: the task stays as it was.
    let src = "- [ ] w | v\n  -|-\n\n> - [ ] q | r\n>   -|-\n";
    let n = parse(src);
    // (A quoted item is no task anyway, R-3.1.11; its table is not a block either.)
    assert_eq!(titles(&n), ["w | v"]);
    assert!(
        n.blocks.iter().all(|b| b.kind != BlockKind::Table),
        "{:?}",
        n.blocks
    );
    // A table in a task's description is one, and holds no task.
    let src = "- [ ] task\n  | - [ ] a | b |\n  |---|---|\n  | - [ ] c | d |\n";
    let n = parse(src);
    assert_eq!(titles(&n), ["task"]);
    assert_eq!(
        tables(src),
        [(
            2,
            4,
            vec![Alignment::None; 2],
            cells(&[&["- [ ] a", "b"], &["- [ ] c", "d"]])
        )]
    );
}

#[test]
fn r_3_1_69_pipes_code_crlf_quotes_and_the_end_of_the_file() {
    use Alignment::{Left, None as N};
    // R-3.1.69: an unescaped pipe in a code span still splits the cell, as in GFM.
    assert_eq!(
        tables("| `a|b` | c |\n|-|-|-|\n"),
        [(1, 2, vec![N, N, N], cells(&[&["`a", "b`", "c"]]))]
    );
    // CRLF: cells and rows stop before the terminator.
    let src = "| a | b |\r\n|:--|---|\r\n| c | d |\r\n";
    let n = parse(src);
    assert_eq!(
        tables(src),
        [(1, 3, vec![Left, N], cells(&[&["a", "b"], &["c", "d"]]))]
    );
    assert_eq!(&src[n.blocks[0].span.range()], src);
    assert_eq!(
        &src[n.blocks[0].table.as_ref().unwrap().rows[1].span.range()],
        "| c | d |"
    );
    // In a quote: rows are whole lines, their `>` markers included.
    let src = "> | q | r |\n> |---|---|\n> | s | t |\n";
    let n = parse(src);
    assert_eq!(
        tables(src),
        [(1, 3, vec![N, N], cells(&[&["q", "r"], &["s", "t"]]))]
    );
    assert_eq!(
        &src[n.blocks[1].table.as_ref().unwrap().rows[0].span.range()],
        "> | q | r |"
    );
    // At the end of a file without a line break, after a paragraph a leading pipe interrupts.
    let src = "para\n| h | i |\n|-|-|\nj";
    let n = parse(src);
    assert_eq!(
        tables(src),
        [(2, 4, vec![N, N], cells(&[&["h", "i"], &["j", ""]]))]
    );
    assert_eq!(n.blocks[0].span.end, src.len());
    // Escapes: `\\|` drops both backslashes; other escapes stay.
    let src = "| a\\\\|b \\* | c |\n|-|-|\n";
    let n = parse(src);
    assert_eq!(tables(src)[0].3[0], ["a\\\\|b \\*", "c"]);
    let escapes = &n.blocks[0].table.as_ref().unwrap().escapes;
    assert_eq!(
        escapes.iter().map(|e| &src[e.range()]).collect::<Vec<_>>(),
        ["\\\\"]
    );
    // Not tables: a setext heading, a rule, a delimiter row with nothing but dashes, a lone row.
    assert_eq!(tables("Title\n---\n\n***\n\na | b\n\n- | -\n"), []);
    // Links and tags in cells are read as anywhere else.
    let n = parse("| [[Note]] | #tag |\n|-|-|\n");
    assert_eq!(n.links.len(), 1);
    assert_eq!(n.tags.len(), 1);
}

#[test]
fn r_3_1_69_table_json() {
    // R-3.1.69
    let v = serde_json::to_value(parse("| a | b |\n|:-:|--:|\n| \\| | d |\n")).unwrap();
    let block = &v["blocks"][0];
    assert_eq!(block["kind"], "table");
    assert_eq!(
        block["table"]["alignments"],
        serde_json::json!(["center", "right"])
    );
    assert_eq!(block["table"]["rows"][1]["line"], 3);
    assert_eq!(
        block["table"]["rows"][1]["cells"][0],
        serde_json::json!({"start": 22, "end": 24})
    );
    assert_eq!(
        block["table"]["escapes"],
        serde_json::json!([{"start": 22, "end": 23}])
    );
    let v = serde_json::to_value(parse("> q\n\n| a |\n|-|\n")).unwrap();
    assert!(v["blocks"][0].get("table").is_none());
    assert!(v["blocks"][1]["table"].get("escapes").is_none());
}

/// `src` holds no formula, and its links, tags, styles and headings are those of the parse
/// without math (R-3.1.73: a turned-down span reads as it does without math).
fn assert_reads_without_math(src: &str) {
    let n = parse(src);
    let old = math_props::without_math(src);
    assert!(n.math.is_empty(), "{src:?}");
    assert_eq!(n.links, old.links, "{src:?}");
    assert_eq!(n.tags, old.tags, "{src:?}");
    assert_eq!(n.inline_styles, old.inline_styles, "{src:?}");
    assert_eq!(n.headings, old.headings, "{src:?}");
}

#[test]
fn r_3_1_73_a_turned_down_price_keeps_its_links_and_code_spans() {
    // R-3.1.73: currency text reads as the text it is. pulldown-cmark reads `$5 … US$` as one
    // formula, which the guard turns down; the markdown link in it still counts, and a code
    // span in it holds no tag or link (R-3.1.8), as in the parse without math.
    for src in [
        "Licence $5/seat, see [pricing](Pricing.md) (or US$4).\n",
        "$5 per run of `#nightly` / `[[Draft]]` **bold** (US$4)\n",
        "# Price $5 see [pricing](Pricing.md) US$4\n",
    ] {
        assert_reads_without_math(src);
    }
    let n = parse("Licence $5/seat, see [pricing](Pricing.md) (or US$4).\n");
    assert_eq!(n.links.len(), 1);
    assert_eq!(parse("$5 per run of `#nightly` (US$4)\n").tags, []);
}

#[test]
fn r_3_1_73_a_turned_down_price_is_read_again_when_the_note_holds_every_marker() {
    // R-3.1.73. Regression: the guard's marker had to be a character the note never held, so a
    // note holding all of `%;,?/:"'@^+` kept the first reading, and the link in its price span
    // was lost. The dollars are now put back by position, the note's own markers kept.
    let all = "50% off; ok? a/b: 'q' \"r\" @x ^id a+b, end\n\n";
    for line in [
        "Licence $5/seat, see [pricing](Pricing.md) (or US$4).\n",
        "Licence $5/seat; 50% off? see [a: 'b' \"c\" @d ^e f+g](Pricing.md?a=1%2C) (or US$4).\n",
        "$5 per `#nightly; 50%` @x ^y [p](P.md) (US$4)\n",
        "Fees $5% [p](a$5%.md) [q](%b.md) US$4\n",
        "Fees $5 [p](P.md \"t%\") ~~x%~~ US$4\n",
    ] {
        assert_reads_without_math(&format!("{all}{line}"));
    }
    let n = parse(&format!(
        "{all}Licence $5/seat, see [pricing](Pricing.md) (or US$4).\n"
    ));
    assert_eq!(n.links.len(), 1);
}

#[test]
fn r_3_1_73_a_formula_in_a_quote_has_its_tex_without_the_markers() {
    // R-3.1.73: `tex` is the TeX; a quote's `> ` markers are in `content_span` only.
    let n = parse("> $$\n> \\sum x\n> $$\n");
    assert_eq!(n.math.len(), 1);
    assert!(!n.math[0].tex.contains('>'), "{:?}", n.math[0].tex);
    assert!(n.math[0].tex.contains("\\sum x"));
    let n = parse("Euler: $e^{i\\pi}$\n");
    assert_eq!(n.math[0].tex, "e^{i\\pi}");
}

/// Each formula as written, and whether it is display math (R-3.1.73).
fn formulas(text: &str) -> Vec<(bool, &str, &str)> {
    parse(text)
        .math
        .iter()
        .map(|m| {
            (
                m.display,
                &text[m.span.range()],
                &text[m.content_span.range()],
            )
        })
        .collect()
}

#[test]
fn r_3_1_73_formulas_are_read_inline_and_display() {
    // R-3.1.73: `$…$` and `$$…$$`, as pulldown-cmark reads them.
    assert_eq!(
        formulas("Euler: $e^{i\\pi} + 1 = 0$ and\n\n$$\n\\int_0^1 x\\,dx\n$$\n"),
        [
            (false, "$e^{i\\pi} + 1 = 0$", "e^{i\\pi} + 1 = 0"),
            (true, "$$\n\\int_0^1 x\\,dx\n$$", "\n\\int_0^1 x\\,dx\n"),
        ]
    );
    assert_eq!(formulas("a $$x$$ b"), [(true, "$$x$$", "x")]);
    // The opening `$` is not followed by white space, the closing one not preceded by it.
    assert_eq!(formulas("$ x$ and $x $ and $ x $"), []);
    // `\$` is a dollar (CommonMark's backslash escape).
    assert_eq!(formulas("\\$x$ and \\$5"), []);
    assert_eq!(formulas("`$x$` in code"), []);
    assert_eq!(formulas("```\n$x$\n```\n"), []);
    // A task's title can hold one; its tokens are parsed as before.
    let n = parse("- [ ] Solve $x^2 = 4$ @due(2026-12-01)\n");
    assert_eq!(n.math.len(), 1);
    assert_eq!(n.tasks[0].title, "Solve $x^2 = 4$");
    assert!(n.tasks[0].tokens.iter().any(|t| t.key == "due"));
}

#[test]
fn r_3_1_73_currency_text_in_a_heading_reads_without_its_markup() {
    // R-3.1.73, R-3.1.7. Regression (found by r_3_1_73_prices_are_never_formulas): pulldown-cmark
    // paired `$5 **bold** ($` as a formula, the guard refused it (a digit follows), and the
    // heading kept its raw text, `**` included, so the heading (and the heading path of the task
    // under it) differed from the parse without math.
    let src = "# Head $5 **bold** ($5)
- [ ] task
";
    let n = parse(src);
    assert_eq!(n.math, Vec::new());
    assert_eq!(n.headings[0].text, "Head $5 bold ($5)");
    assert_eq!(n.tasks, math_props::without_math(src).tasks);
    // A link's text too; a strikethrough's tildes stay, as they do elsewhere in heading text.
    let link = parse(
        "[$5 **a** ~~b~~ $5](x.md)
",
    );
    let written = "[$5 **a** ~~b~~ $5](x.md)\n";
    assert_eq!(
        link.links[0].text,
        math_props::without_math(written).links[0].text
    );
    let struck = "# $1 ~~old~~ $2
";
    assert_eq!(
        parse(struck).headings,
        math_props::without_math(struck).headings
    );
}

#[test]
fn r_3_1_73_the_currency_guard_keeps_prices_text() {
    // R-3.1.73 (assumed 2026-11-30, not confirmed; notes-round §Q16): inline math whose closing
    // `$` is followed by a digit is text, as pandoc's `tex_math_dollars` reads it. pulldown-cmark
    // alone reads `$20–$30` as the formula `20–` (verified here, notes-round §2).
    let pulldown = Parser::new_ext("$20–$30", Options::ENABLE_MATH)
        .any(|e| matches!(e, Event::InlineMath(ref m) if m.as_ref() == "20–"));
    assert!(
        pulldown,
        "pulldown-cmark reads `$20–$30` as math without the guard"
    );
    for text in [
        "$5",
        "It costs $5 and $10.",
        "between $20–$30 a month",
        "US$5 and US$10",
        "5 $ each",
        "CHF 5.–",
        "$20,000 and $30,000",
    ] {
        assert_eq!(formulas(text), [], "{text}");
    }
    // A real formula after a price still counts.
    assert_eq!(formulas("$20–$30, then $x$."), [(false, "$x$", "x")]);
    // A formula followed by a letter or punctuation is one.
    assert_eq!(
        formulas("$x$s and $y$."),
        [(false, "$x$", "x"), (false, "$y$", "y")]
    );
}

#[test]
fn r_3_1_8_nothing_inside_a_formula_is_a_link_or_tag() {
    // R-3.1.8 extended by R-3.1.73 (assumed 2026-11-30, not confirmed; notes-round §Q17): a
    // formula is like a code span.
    let n = parse("$[[Note]] #tag$ but [[Other]] #real\n");
    assert_eq!(
        n.links
            .iter()
            .map(|l| l.target.as_str())
            .collect::<Vec<_>>(),
        ["Other"]
    );
    assert_eq!(
        n.tags.iter().map(|t| t.tag.as_str()).collect::<Vec<_>>(),
        ["real"]
    );
    // Currency text keeps them.
    let n = parse("$20 for [[Note]] #tag $30 then $5\n");
    assert_eq!(n.links.len(), 1);
    assert_eq!(n.tags.len(), 1);
    // A heading keeps the formula as written, so the title does not change (R-3.1.7).
    let n = parse("# Euler $e^{i\\pi}$\n");
    assert_eq!(n.title, "Euler $e^{i\\pi}$");
    let v = serde_json::to_value(&n).unwrap();
    assert_eq!(v["math"][0]["display"], false);
    assert!(
        serde_json::to_value(parse("no math"))
            .unwrap()
            .get("math")
            .is_none()
    );
}

mod math_props {
    use super::*;
    use proptest::prelude::*;

    pub(super) fn without_math(text: &str) -> ParsedNote {
        ParsedNote::parse_without_math(VaultPath::new("notes/Plan.md").unwrap(), text)
    }

    const PROSE: &[&str] = &[
        "the",
        "costs",
        "about",
        "#tag",
        "[[Note]]",
        "**bold**",
        "`code`",
        "- [ ] task",
        "# Head",
        "> quote",
        "\n",
        "\n\n",
        ", ",
        "x^2",
        "a_b",
        "\\",
        "{",
        "}",
        "|",
        "@due(2026-12-01)",
        "[pricing](Pricing.md)",
        "`#tag`",
        "`[[X]]`",
        // Every guard marker (R-3.1.73), so no marker is free in the note.
        "50%; ok? a/b: 'q' \"r\" @x ^id a+b,",
        "[p%](a%;b.md)",
        "`%`",
    ];
    const PRICES: &[&str] = &[
        "$5",
        "$5 and $10",
        "$20–$30",
        "5 $",
        "US$5",
        "CHF 5.–",
        "$20,000",
        "$1.50",
        "($5)",
        "US$4",
        "(US$4)",
    ];
    const MATH: &[&str] = &["$x$", "$$y$$", "$a + b$", "$$\nz\n$$", "$e^{i\\pi}$", "\\$"];

    fn text(words: &'static [&'static str]) -> impl Strategy<Value = String> {
        proptest::collection::vec(proptest::sample::select(words), 0..30).prop_map(|w| w.join(" "))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// R-3.1.73: text without a `$` parses exactly as before formulas were read.
        #[test]
        fn r_3_1_73_text_without_a_dollar_parses_as_before(src in text(PROSE), free in "[^$]{0,80}") {
            // R-3.1.73
            for s in [src, free] {
                prop_assert_eq!(parse(&s), without_math(&s), "{:?}", s);
            }
        }

        /// R-3.1.73: prose with prices in any of the usual forms holds no formula, and its links
        /// and tags are those of the parse without math.
        #[test]
        fn r_3_1_73_prices_are_never_formulas(words in proptest::collection::vec(
            proptest::sample::select([PROSE, PRICES].concat()), 0..30)) {
            // R-3.1.73
            let src = words.join(" ");
            let n = parse(&src);
            prop_assert!(n.math.is_empty(), "{:?}: {:?}", src, n.math);
            let old = without_math(&src);
            prop_assert_eq!(&n.links, &old.links);
            prop_assert_eq!(&n.tags, &old.tags);
            prop_assert_eq!(&n.tasks, &old.tasks);
            prop_assert_eq!(&n.inline_styles, &old.inline_styles);
            prop_assert_eq!(&n.headings, &old.headings);
        }

        /// R-3.1.73, R-3.1.25: with formulas the parse changes nothing, and every formula's span
        /// holds its dollars around its content, never followed by a digit when inline.
        #[test]
        fn r_3_1_73_formula_spans_hold_their_dollars(words in proptest::collection::vec(
            proptest::sample::select([PROSE, PRICES, MATH].concat()), 0..30)) {
            // R-3.1.73, R-3.1.25
            let src = words.join(" ");
            prop_assert_eq!(apply_edits(&src, &[]).unwrap(), src.clone());
            let n = parse(&src);
            let mut last = 0;
            for m in &n.math {
                let d = if m.display { "$$" } else { "$" };
                prop_assert!(m.span.start >= last);
                last = m.span.end;
                prop_assert!(src[m.span.range()].starts_with(d) && src[m.span.range()].ends_with(d));
                prop_assert_eq!(m.content_span, Span::new(m.span.start + d.len(), m.span.end - d.len()));
                if !m.display {
                    prop_assert!(!src.as_bytes().get(m.span.end).is_some_and(u8::is_ascii_digit));
                }
                // Nothing inside is a link or tag (R-3.1.8).
                prop_assert!(!n.links.iter().any(|l| m.span.contains(l.span)));
                prop_assert!(!n.tags.iter().any(|t| m.span.contains(t.span)));
            }
        }
    }
}
