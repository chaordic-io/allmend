// SPDX-License-Identifier: AGPL-3.0-or-later
//! Links the app writes and shows (R-3.10.38, R-3.6.21): every written link resolves back to what
//! was picked, tasks get an id when picked, and chips and preview cards read the index alone.

use std::time::Instant;

use proptest::prelude::*;

use super::*;
use crate::model::{LinkKind, LinkSyntax, TaskStatus};
use crate::ops::Claimant;
use crate::session::api::{
    FileKind, LinkPreview, LinkQuery, LinkState, LinkTo, PreviewPart, SearchKind,
};
use crate::vault::ClaimMode;

fn note_to(path: &str) -> LinkTo {
    LinkTo::Note {
        path: vp(path),
        heading: None,
    }
}

fn wiki(target: &str) -> LinkQuery {
    LinkQuery {
        kind: LinkKind::Note,
        syntax: LinkSyntax::Wiki,
        target: target.into(),
        heading: None,
        from: None,
    }
}

fn task_link(id: &str) -> LinkQuery {
    LinkQuery {
        kind: LinkKind::Task,
        syntax: LinkSyntax::Wiki,
        target: id.into(),
        heading: None,
        from: None,
    }
}

/// The task `id` claimed by the agent `claude` (R-3.3.79), unassigned.
fn claim_by_claude(s: &mut Session, id: &str) {
    let id = crate::ids::TaskId::parse(id).unwrap();
    let at = s.locate(&s.task_by_id(&id).unwrap()).unwrap();
    let claude = Claimant {
        by: Some("agent:claude".into()),
        instance: Some("one".into()),
        mode: Some(ClaimMode::Unassigned),
    };
    let r = s
        .claim(&at, &claude, false, &Actor::Agent("claude".into()))
        .unwrap();
    assert!(
        matches!(r, crate::session::ClaimResult::Claimed { .. }),
        "{r:?}"
    );
}

/// Each preview line's parts as the text they show, joined.
fn texts(lines: &[Vec<PreviewPart>]) -> Vec<String> {
    lines
        .iter()
        .map(|parts| {
            parts
                .iter()
                .map(|p| match p {
                    PreviewPart::Text { text } | PreviewPart::Link { text } => text.as_str(),
                    PreviewPart::Embed { name } => name.as_str(),
                })
                .collect()
        })
        .collect()
}

const PLAN: &str = "# Plan\n\n## Budget\n\n- [ ] Book the venue @id(t-book)\n- [x] Pick a date\n- [ ] Send invites @blocked-by(t-book) @id(t-send)\n";

#[test]
fn r_3_10_38_a_link_target_resolves_back_to_its_note_even_with_a_shared_title() {
    // Two notes titled "Plan": the title names only one of them, so the other is named by its
    // file name, and two of the same file name by their paths (regression: `[[` suggestions
    // wrote the title, which could point at the other note).
    let (s, _) = session(&[
        ("Plan.md", PLAN),
        ("Work/Plan.md", "# Plan\n\nAt work.\n"),
        ("Home/Notes.md", "# Plan\n\nAt home.\n"),
        ("Weird.md", "# A #hash title\n"),
    ]);
    for path in ["Plan.md", "Work/Plan.md", "Home/Notes.md", "Weird.md"] {
        let target = s.link_target(&vp(path)).unwrap();
        let link = s
            .link_for(&vp("Inbox.md"), &note_to(path), None, false)
            .unwrap();
        assert_eq!(link, format!("[[{target}]]"));
        assert_eq!(
            s.resolve_link(
                &vp("Inbox.md"),
                &crate::index::LinkRef {
                    kind: LinkKind::Note,
                    syntax: LinkSyntax::Wiki,
                    target: target.clone()
                }
            ),
            Some(crate::index::LinkTarget::Note(vp(path))),
            "{path} as {target}"
        );
    }
    // The title with a `#` would read as a heading: the file name names it.
    assert_eq!(s.link_target(&vp("Weird.md")).as_deref(), Some("Weird"));
    // `[[` suggestions write the same (R-3.6.21).
    let hits = s.suggest("Plan", &[SearchKind::Notes], None);
    for h in &hits {
        assert_eq!(
            s.link_target(&h.path).as_deref(),
            Some(h.insert.as_str()),
            "{h:?}"
        );
    }
    assert!(hits.len() >= 3, "{hits:?}");
}

#[test]
fn r_3_10_38_links_are_written_with_text_only_when_it_adds_something() {
    let (s, _) = session(&[("Plan.md", PLAN)]);
    let from = vp("Inbox.md");
    let w = |to: &LinkTo, text: Option<&str>, cell: bool| s.link_for(&from, to, text, cell);
    assert_eq!(w(&note_to("Plan.md"), None, false).unwrap(), "[[Plan]]");
    assert_eq!(
        w(&note_to("Plan.md"), Some("Plan"), false).unwrap(),
        "[[Plan]]"
    );
    assert_eq!(
        w(&note_to("Plan.md"), Some("the plan"), false).unwrap(),
        "[[Plan|the plan]]"
    );
    // In a table cell a `|` would end the cell: no text (R-3.1.69).
    assert_eq!(
        w(&note_to("Plan.md"), Some("the plan"), true).unwrap(),
        "[[Plan]]"
    );
    let heading = LinkTo::Note {
        path: vp("Plan.md"),
        heading: Some("Budget".into()),
    };
    assert_eq!(w(&heading, None, false).unwrap(), "[[Plan#Budget]]");
    assert_eq!(
        w(&heading, Some("money"), false).unwrap(),
        "[[Plan#Budget|money]]"
    );
    let task = LinkTo::Task {
        id: crate::ids::TaskId::parse("t-book").unwrap(),
    };
    assert_eq!(w(&task, None, false).unwrap(), "[[@t-book]]");
    assert_eq!(
        w(&task, Some("Book the venue"), false).unwrap(),
        "[[@t-book]]"
    );
    assert_eq!(
        w(&task, Some("the venue"), false).unwrap(),
        "[[@t-book|the venue]]"
    );
    let web = LinkTo::Web {
        address: "https://example.org/a?b=1".into(),
    };
    assert_eq!(
        w(&web, Some("Example"), false).unwrap(),
        "[Example](https://example.org/a?b=1)"
    );
    assert_eq!(
        w(&web, None, false).unwrap(),
        "[https://example.org/a?b=1](https://example.org/a?b=1)"
    );
}

#[test]
fn r_3_10_38_what_cant_be_a_link_is_refused_with_why() {
    let (s, _) = session(&[("Plan.md", PLAN)]);
    let from = vp("Inbox.md");
    for bad in ["a [b", "a ]b", "two\\nlines", "two\\rlines"] {
        let bad = bad.replace("\\n", "\n").replace("\\r", "\r");
        let e = s
            .link_for(&from, &note_to("Plan.md"), Some(&bad), false)
            .unwrap_err();
        assert_eq!((e.code, e.field), ("invalid", Some("text")), "{bad:?}");
    }
    for address in [
        "ftp://x.org",
        "https://a b.org",
        "https://x.org/(a)",
        "example.org",
    ] {
        let e = s
            .link_for(
                &from,
                &LinkTo::Web {
                    address: address.into(),
                },
                None,
                false,
            )
            .unwrap_err();
        assert_eq!(e.field, Some("address"), "{address}");
    }
    let missing = s
        .link_for(&from, &note_to("Nope.md"), None, false)
        .unwrap_err();
    assert_eq!(missing.code, "notFound");
    let no_task = LinkTo::Task {
        id: crate::ids::TaskId::parse("t-none").unwrap(),
    };
    assert_eq!(
        s.link_for(&from, &no_task, None, false).unwrap_err().code,
        "notFound"
    );
    let bad_heading = LinkTo::Note {
        path: vp("Plan.md"),
        heading: Some("a|b".into()),
    };
    assert_eq!(
        s.link_for(&from, &bad_heading, None, false)
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[test]
fn r_3_10_38_ensure_id_gives_a_task_an_id_once_in_history() {
    let (mut s, _) = session(&[("Plan.md", PLAN)]);
    // `[[@` suggests a task without an id too, with where it is (R-3.6.21).
    let hit = s
        .suggest("Pick a date", &[SearchKind::Tasks], None)
        .into_iter()
        .find(|h| h.label == "Pick a date")
        .unwrap();
    assert_eq!(hit.insert, "");
    let at = hit.task.clone().unwrap();
    assert_eq!(at.id, None);
    let before = s.history(&HistoryFilter::default()).unwrap().len();
    let r = s
        .apply_ops(&[Op::EnsureId { task: at.clone() }], &APP)
        .unwrap();
    let id = r.task.and_then(|t| t.id).unwrap();
    assert!(
        s.read_note(&vp("Plan.md"))
            .unwrap()
            .text
            .contains(&format!("- [x] Pick a date @id({id})"))
    );
    assert_eq!(
        s.history(&HistoryFilter::default()).unwrap().len(),
        before + 1
    );
    // Again: it has one, nothing is written.
    let again = s
        .apply_ops(
            &[Op::EnsureId {
                task: s.task_by_id(&id).unwrap(),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(again.task.and_then(|t| t.id), Some(id));
    assert_eq!(
        s.history(&HistoryFilter::default()).unwrap().len(),
        before + 1
    );
    // The suggestion now carries the id.
    let hit = s
        .suggest("Pick a date", &[SearchKind::Tasks], None)
        .into_iter()
        .find(|h| h.label == "Pick a date")
        .unwrap();
    assert!(hit.insert.starts_with("@t-"), "{hit:?}");
}

#[test]
fn r_3_10_38_link_states_for_chips() {
    let (s, _) = session(&[("Plan.md", PLAN), ("logo.png", "png")]);
    let from = vp("Inbox.md");
    let q = |kind, syntax, target: &str, heading: Option<&str>| LinkQuery {
        kind,
        syntax,
        target: target.into(),
        heading: heading.map(str::to_owned),
        from: None,
    };
    let states = s.link_states(
        &from,
        &[
            wiki("Plan"),
            q(LinkKind::Note, LinkSyntax::Wiki, "Plan", Some("Budget")),
            q(LinkKind::Note, LinkSyntax::Wiki, "Plan", Some("Nope")),
            q(LinkKind::Task, LinkSyntax::Wiki, "t-send", None),
            q(
                LinkKind::External,
                LinkSyntax::Markdown,
                "https://example.org",
                None,
            ),
            wiki("Nowhere"),
        ],
    );
    assert_eq!(
        states[0],
        LinkState::Note {
            path: vp("Plan.md"),
            title: "Plan".into(),
            heading_found: None
        }
    );
    assert!(matches!(
        &states[1],
        LinkState::Note {
            heading_found: Some(true),
            ..
        }
    ));
    assert!(matches!(
        &states[2],
        LinkState::Note {
            heading_found: Some(false),
            ..
        }
    ));
    match &states[3] {
        LinkState::Task {
            title,
            status,
            blocked,
            held_by,
            line,
            ..
        } => {
            assert_eq!(
                (title.as_str(), *status, *blocked, held_by.len(), *line),
                ("Send invites", TaskStatus::Open, true, 0, 7)
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        states[4],
        LinkState::Web {
            address: "https://example.org".into()
        }
    );
    assert_eq!(states[5], LinkState::Missing);
}

#[test]
fn r_3_10_38_a_preview_card_shows_a_notes_first_lines_and_a_tasks_detail() {
    let long = format!(
        "---\ntags: [a]\n---\n# Long\n\n{}\n",
        (1..=9)
            .map(|i| format!("Line {i}"))
            .collect::<Vec<_>>()
            .join("\n\n")
    );
    let (s, _) = session(&[("Plan.md", PLAN), ("Folder/Long.md", &long)]);
    let from = vp("Inbox.md");
    match s.link_preview(&from, &wiki("Long")).unwrap() {
        LinkPreview::Note {
            title,
            folder,
            lines,
            ..
        } => {
            assert_eq!(title, "Long");
            assert_eq!(folder.as_deref(), Some("Folder"));
            // Frontmatter and the title left out, at most 5 lines (as text parts, R-3.10.38).
            assert_eq!(
                texts(&lines),
                ["Line 1", "Line 2", "Line 3", "Line 4", "Line 5"]
            );
        }
        other => panic!("{other:?}"),
    }
    let task = LinkQuery {
        kind: LinkKind::Task,
        syntax: LinkSyntax::Wiki,
        target: "t-book".into(),
        heading: None,
        from: None,
    };
    match s.link_preview(&from, &task).unwrap() {
        LinkPreview::Task { task } => assert_eq!(task.task.title, "Book the venue"),
        other => panic!("{other:?}"),
    }
    assert_eq!(s.link_preview(&from, &wiki("Nowhere")), None);
}

#[test]
fn r_3_10_38_two_thousand_links_within_budget() {
    // R-3.10.38: a note with 2,000 links gets their states under 20 ms in a release build (20
    // times that in a debug build, as the index's benchmarks allow); held tasks included, with
    // a claim status (held by their assignees) and without one (claim notes in history).
    let slack: u32 = if cfg!(debug_assertions) { 20 } else { 1 };
    let notes: Vec<(String, String)> = (0..200)
        .map(|i| {
            let held = if i % 4 == 0 {
                " @status(In progress) @assign(sam)"
            } else {
                ""
            };
            (
                format!("N{i}.md"),
                format!("# Note {i}\n\n- [ ] Task {i}{held} @id(t-a{i:03})\n"),
            )
        })
        .collect();
    let files = borrowed(&notes);
    let links: Vec<LinkQuery> = (0..2_000)
        .map(|i| {
            if i % 2 == 0 {
                wiki(&format!("Note {}", i % 200))
            } else {
                task_link(&format!("t-a{:03}", (i / 2) % 200))
            }
        })
        .collect();
    let mut without_statuses = VaultConfig::new("Personal", "UTC");
    without_statuses.statuses = Some(Vec::new());
    for config in [VaultConfig::new("Personal", "UTC"), without_statuses] {
        let (mut s, _) = session_configured(Arc::new(MemoryFs::new()), config, &files);
        for i in (1..200).step_by(10) {
            claim_by_claude(&mut s, &format!("t-a{i:03}"));
        }
        let t0 = Instant::now();
        let states = s.link_states(&vp("Inbox.md"), &links);
        let ms = t0.elapsed().as_millis();
        assert_eq!(states.len(), 2_000);
        assert!(states.iter().all(|st| !matches!(st, LinkState::Missing)));
        let held = states
            .iter()
            .filter(|st| matches!(st, LinkState::Task { held_by, .. } if !held_by.is_empty()))
            .count();
        assert!(held >= 100, "{held} held");
        assert!(ms < u128::from(20 * slack), "{ms} ms");
    }
}

#[test]
fn r_3_10_38_a_heading_link_is_found_whatever_its_case_or_normal_form() {
    // Regression: the chip compared headings exactly, so `[[Plan#budget]]` showed as not
    // found while lint and context packs (`ParsedNote::has_heading`) found it.
    let (s, _) = session(&[("Plan.md", PLAN), ("Menu.md", "# Menu\n\n## Café\n")]);
    let q = |target: &str, heading: &str| LinkQuery {
        heading: Some(heading.into()),
        ..wiki(target)
    };
    let states = s.link_states(
        &vp("Inbox.md"),
        &[
            q("Plan", "budget"),
            q("Plan", " BUDGET "),
            q("Menu", "Cafe\u{301}"),
            q("Menu", "Tea"),
        ],
    );
    let found: Vec<Option<bool>> = states
        .iter()
        .map(|st| match st {
            LinkState::Note { heading_found, .. } => *heading_found,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(found, [Some(true), Some(true), Some(true), Some(false)]);
}

#[test]
fn r_3_10_38_a_chip_names_who_holds_a_task() {
    let notes = "# Inbox\n- [ ] By hand @status(In progress) @assign(sam) @id(t-hand)\n- [ ] Write docs @id(t-docs)\n- [ ] Free @id(t-free)\n";
    let (mut s, _) = session(&[("Inbox.md", notes)]);
    claim_by_claude(&mut s, "t-docs");
    let held: Vec<Vec<String>> = s
        .link_states(
            &vp("Inbox.md"),
            &[
                task_link("t-hand"),
                task_link("t-docs"),
                task_link("t-free"),
            ],
        )
        .into_iter()
        .map(|st| match st {
            LinkState::Task { held_by, .. } => held_by,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        held,
        [
            vec!["sam".to_owned()],
            vec!["agent:claude".to_owned()],
            vec![]
        ]
    );
}

#[test]
fn r_3_10_38_a_file_link_has_the_kind_the_notes_tree_gives_it() {
    // Regression: links had their own image list, so `.heic` was a plain file on its chip
    // and an image in the notes tree (R-3.10.14, R-3.6.36).
    let (mut s, fs) = session(&[]);
    for name in ["logo.png", "photo.heic", "doc.pdf", "data.csv"] {
        fs.write_atomic(&vp(name), b"bytes").unwrap();
    }
    s.reload().unwrap();
    let from = vp("Inbox.md");
    for (name, kind) in [
        ("logo.png", FileKind::Image),
        ("photo.heic", FileKind::Image),
        ("doc.pdf", FileKind::Pdf),
        ("data.csv", FileKind::Other),
    ] {
        let file = LinkState::File {
            path: vp(name),
            file_kind: kind,
        };
        assert_eq!(s.link_states(&from, &[wiki(name)]), [file], "{name}");
        assert_eq!(
            s.link_preview(&from, &wiki(name)),
            Some(LinkPreview::File {
                path: vp(name),
                file_kind: kind
            }),
            "{name}"
        );
    }
    let web = LinkQuery {
        kind: LinkKind::External,
        syntax: LinkSyntax::Markdown,
        target: "https://example.org".into(),
        heading: None,
        from: None,
    };
    assert_eq!(
        s.link_preview(&from, &web),
        Some(LinkPreview::Web {
            address: "https://example.org".into()
        })
    );
}

#[test]
fn r_3_10_38_a_preview_gives_plain_text_parts_from_the_parse() {
    // Regression: the card got the raw source lines, tokens and markup included.
    let rich = "# Rich\n\n- [ ] Send the menu @blocked-by(t-book) @id(t-menu)\nSee **bold** and [[Plan|the plan]], [[Plan]], [[Plan#Budget]] and [[@t-book]].\n<!-- a\nhidden note -->\n```\n- [ ] not a task\n```\n\n---\n![[logo.png]]\n> quoted _text_ [site](https://example.org)\n## Next\nNot shown: five lines are enough.\n";
    let (s, _) = session(&[("Plan.md", PLAN), ("Rich.md", rich), ("logo.png", "png")]);
    let Some(LinkPreview::Note { lines, .. }) = s.link_preview(&vp("Inbox.md"), &wiki("Rich"))
    else {
        panic!("no note preview");
    };
    let text = |t: &str| PreviewPart::Text { text: t.into() };
    let link = |t: &str| PreviewPart::Link { text: t.into() };
    assert_eq!(
        lines,
        vec![
            vec![text("Send the menu")],
            vec![
                text("See bold and "),
                link("the plan"),
                text(", "),
                link("Plan"),
                text(", "),
                link("Plan › Budget"),
                text(" and "),
                link("Book the venue"),
                text("."),
            ],
            vec![PreviewPart::Embed {
                name: "logo.png".into()
            }],
            vec![text("quoted text "), link("site")],
            vec![text("Next")],
        ]
    );
}

#[test]
fn r_3_10_38_a_comment_opener_in_a_code_block_hides_nothing() {
    // Regression: an unclosed `<!--` inside a fence opened a comment that hid the rest of the
    // note, and a line starting with a closed comment was dropped whole.
    let snippets = "# Snippets\n\n```html\n<!--[if IE]>\n```\nUse the polyfill.\n<!-- todo --> Real text\n<!-- open\nstill hidden --> after\nLast.\n";
    let (s, _) = session(&[("Snippets.md", snippets)]);
    let Some(LinkPreview::Note { lines, .. }) = s.link_preview(&vp("Inbox.md"), &wiki("Snippets"))
    else {
        panic!("no note preview");
    };
    assert_eq!(
        texts(&lines),
        ["Use the polyfill.", "Real text", "after", "Last."]
    );
}

#[test]
fn r_3_10_38_a_comment_opener_in_a_code_span_hides_nothing() {
    // Regression (review): a `<!--` inside backticks opened a comment that hid the rest of the
    // line and every line after it.
    let code = "# Code\n\nWrite `<!--` to start a comment\nThe next line.\nLast.\n";
    let (s, _) = session(&[("Code.md", code)]);
    let Some(LinkPreview::Note { lines, .. }) = s.link_preview(&vp("Inbox.md"), &wiki("Code"))
    else {
        panic!("no note preview");
    };
    assert_eq!(
        texts(&lines),
        ["Write <!-- to start a comment", "The next line.", "Last."]
    );
}

#[test]
fn r_3_10_38_a_link_inside_a_comment_is_left_out() {
    // Review: a comment's cut wins over a link inside it, in the middle of a line or open to
    // its end; the text before the opener stays.
    let hiding = "# Hiding\n\nx <!-- [[Plan]] --> z\nIntro <!-- draft [[Plan]]\n[[Plan]] still hidden -->\nShown [[Plan]].\n";
    let (s, _) = session(&[("Plan.md", PLAN), ("Hiding.md", hiding)]);
    let Some(LinkPreview::Note { lines, .. }) = s.link_preview(&vp("Inbox.md"), &wiki("Hiding"))
    else {
        panic!("no note preview");
    };
    let text = |t: &str| PreviewPart::Text { text: t.into() };
    assert_eq!(
        lines,
        vec![
            vec![text("x z")],
            vec![text("Intro")],
            vec![
                text("Shown "),
                PreviewPart::Link {
                    text: "Plan".into()
                },
                text(".")
            ],
        ]
    );
}

#[test]
fn r_3_10_38_a_preview_stops_at_three_hundred_characters() {
    let long = format!("# Long\n\n{}\n\nNext line.\n", "a".repeat(400));
    let titled = "---\ntitle: Long two\n---\n# Long two\n\nBody.\n";
    let (s, _) = session(&[("Long.md", &long), ("Two.md", titled)]);
    let from = vp("Inbox.md");
    let Some(LinkPreview::Note { lines, .. }) = s.link_preview(&from, &wiki("Long")) else {
        panic!("no note preview");
    };
    assert_eq!(texts(&lines), ["a".repeat(300)]);
    // A title heading that repeats the frontmatter's title is left out too.
    let Some(LinkPreview::Note { lines, .. }) = s.link_preview(&from, &wiki("Long two")) else {
        panic!("no note preview");
    };
    assert_eq!(texts(&lines), ["Body."]);
}

#[test]
fn r_3_10_38_in_a_table_cell_no_pipe_reaches_the_row() {
    // R-3.1.69: a `|` in a cell ends it; a web link's text with one gives way to the address,
    // and an address with one is written `%7C` (review question delta1#2, assumed 2026-11-30, not
    // confirmed; it was refused before).
    let (s, _) = session(&[("Plan.md", PLAN)]);
    let from = vp("Inbox.md");
    let web = |address: &str| LinkTo::Web {
        address: address.into(),
    };
    assert_eq!(
        s.link_for(&from, &web("https://example.org"), Some("a|b"), true)
            .unwrap(),
        "[https://example.org](https://example.org)"
    );
    assert_eq!(
        s.link_for(&from, &web("https://example.org/a|b"), None, true)
            .unwrap(),
        "[https://example.org/a%7Cb](https://example.org/a%7Cb)"
    );
    // Outside a table the same address is fine.
    assert!(
        s.link_for(&from, &web("https://example.org/a|b"), None, false)
            .is_ok()
    );
}

#[test]
fn r_3_10_38_a_note_no_wiki_link_can_name_is_refused() {
    let (s, _) = session(&[("a#b/c#d.md", "# c|d\n")]);
    assert_eq!(s.link_target(&vp("a#b/c#d.md")), None);
    let e = s
        .link_for(&vp("Inbox.md"), &note_to("a#b/c#d.md"), None, false)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
}

#[test]
fn r_3_6_21_a_heading_no_link_can_name_is_not_suggested() {
    // Regression: `Plan#a|b` links to the heading `a` with the text `b`.
    let (s, _) = session(&[(
        "Plan.md",
        "# Plan\n\n## Costs a|b\n\n## Costs x]]y\n\n## Costs ok\n",
    )]);
    let hits = s.suggest("Costs", &[SearchKind::Headings], None);
    let inserts: Vec<&str> = hits.iter().map(|h| h.insert.as_str()).collect();
    assert_eq!(inserts, ["Plan#Costs ok"]);
}

#[test]
fn r_3_2_24_the_note_being_edited_keeps_its_headings_and_tasks_in_its_suggestions() {
    // docs/decisions/2026-12-08-link-suggestions-put-title-matches-first-and-leave-out-the-n.md:
    // the note is not a link to itself, but `[[#…` and `[[@` still reach what is in it.
    let (s, _) = session(&[
        (
            "Launch announcement.md",
            "# Launch announcement\n\nWe launch with a press release.\n\n## Launch press list\n\n- [ ] Launch party invitations @id(t-lpx1)\n",
        ),
        ("Launch plan.md", "# Launch plan\n\nSteps.\n"),
    ]);
    let from = vp("Launch announcement.md");
    let all = [SearchKind::Notes, SearchKind::Headings, SearchKind::Tasks];
    let hits: Vec<(SearchKind, String)> = s
        .suggest("Launch p", &all, Some(&from))
        .into_iter()
        .map(|h| (h.kind, h.insert))
        .collect();
    assert_eq!(
        hits,
        [
            (SearchKind::Notes, "Launch plan".to_owned()),
            (
                SearchKind::Headings,
                "Launch announcement#Launch press list".to_owned()
            ),
            (SearchKind::Headings, "Launch plan#Launch plan".to_owned()),
            (SearchKind::Tasks, "@t-lpx1".to_owned()),
        ]
    );
    // Without it (a capture field) the note is offered, after the title that starts so.
    let notes: Vec<String> = s
        .suggest("Launch p", &[SearchKind::Notes], None)
        .into_iter()
        .map(|h| h.insert)
        .collect();
    assert_eq!(notes, ["Launch plan", "Launch announcement"]);
}

#[test]
fn r_3_2_24_a_limit_keeps_the_first_suggestions_across_kinds() {
    // 2026-12-09 (the owner: `[[` lags on a large vault): a list asks for the hits it shows; they
    // are the whole answer's first, notes then headings then tasks, and a hit left out of the
    // answer (a heading no link can name) takes no place.
    let (s, _) = session(&[
        (
            "Launch announcement.md",
            "# Launch announcement\n\n## Launch a|b\n\n## Launch press list\n\n- [ ] Launch party invitations @id(t-lpx1)\n",
        ),
        ("Launch plan.md", "# Launch plan\n\nSteps.\n"),
    ]);
    let all = [SearchKind::Notes, SearchKind::Headings, SearchKind::Tasks];
    let whole = s.suggest("launch", &all, None);
    assert_eq!(whole.len(), 6);
    for limit in 0..=whole.len() + 1 {
        assert_eq!(
            s.suggest_at_most("launch", &all, None, Some(limit)),
            whole[..limit.min(whole.len())],
            "{limit}"
        );
    }
    assert_eq!(s.suggest_at_most("launch", &all, None, None), whole);
}

#[test]
fn r_3_10_38_ensure_id_on_a_task_that_is_gone_is_not_found() {
    let (mut s, _) = session(&[("Plan.md", PLAN)]);
    let hit = s
        .suggest("Pick a date", &[SearchKind::Tasks], None)
        .into_iter()
        .find(|h| h.label == "Pick a date")
        .unwrap();
    let at = hit.task.unwrap();
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("Plan.md"),
            expected: s.read_note(&vp("Plan.md")).ok().map(|d| d.hash),
            text: "# Plan\n".into(),
        }],
        &APP,
    )
    .unwrap();
    let e = s.apply_ops(&[Op::EnsureId { task: at }], &APP).unwrap_err();
    assert_eq!(e.code, "notFound");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// R-3.10.38: whatever the notes are called, a link written to one resolves back to it,
    /// or is refused; it never points at another note.
    #[test]
    fn r_3_10_38_a_written_link_never_points_elsewhere(
        names in proptest::collection::vec(("[A-Za-z][A-Za-z #|]{0,8}", "[A-Za-z][A-Za-z ]{0,6}", proptest::option::of("[A-Za-z]{1,5}")), 1..6),
    ) {
        let files: Vec<(String, String)> = names
            .iter()
            .enumerate()
            .map(|(i, (title, file, folder))| {
                let path = match folder { Some(f) => format!("{f}/{file}{i}.md"), None => format!("{file}{i}.md") };
                (path, format!("# {title}\n"))
            })
            .collect();
        // A name that is no vault path (a Windows reserved name such as `lpt1.md`, R-3.1.1) can't
        // be a note to link to: the generator makes one now and then.
        prop_assume!(files.iter().all(|(p, _)| VaultPath::new(p).is_ok()));
        let (s, _) = session(&borrowed(&files));
        for (path, _) in &files {
            if let Ok(link) = s.link_for(&vp("Inbox.md"), &note_to(path), None, false) {
                let parsed = crate::format::ParsedNote::parse(vp("Inbox.md"), &link);
                let l = &parsed.links[0];
                let r = crate::index::LinkRef { kind: l.kind, syntax: l.syntax, target: l.target.clone() };
                prop_assert_eq!(s.resolve_link(&vp("Inbox.md"), &r), Some(crate::index::LinkTarget::Note(vp(path))));
            }
        }
    }
}

#[test]
fn r_3_10_38_a_pipe_in_an_address_in_a_table_cell_is_written_percent_encoded() {
    // R-3.10.38, R-3.1.69: a cell's `|` ends the cell, so a `|` in an address is written `%7C`
    // there and the link still works (review question delta1#2; assumed 2026-11-30, not
    // confirmed); outside a cell the address is kept as given.
    let (s, _) = session(&[("Plan.md", PLAN)]);
    let web = LinkTo::Web {
        address: "https://example.org/a|b".into(),
    };
    let from = vp("Inbox.md");
    assert_eq!(
        s.link_for(&from, &web, Some("A|B"), true).unwrap(),
        "[https://example.org/a%7Cb](https://example.org/a%7Cb)"
    );
    assert_eq!(
        s.link_for(&from, &web, Some("Docs"), true).unwrap(),
        "[https://example.org/a%7Cb](https://example.org/a%7Cb)"
    );
    assert_eq!(
        s.link_for(&from, &web, Some("Docs"), false).unwrap(),
        "[Docs](https://example.org/a|b)"
    );
}

#[test]
fn r_3_6_96_a_link_query_may_name_the_note_it_is_written_in() {
    // R-3.6.96: a task list asks for all its titles' links in one call; each link resolves from
    // the note its title is written in, not from the call's `from`.
    let (s, _) = session(&[("Plan.md", PLAN), ("projects/Spec.md", "# Spec\n")]);
    let relative = |from: Option<&str>| LinkQuery {
        kind: LinkKind::Note,
        syntax: LinkSyntax::Markdown,
        target: "Spec.md".into(),
        heading: None,
        from: from.map(vp),
    };
    let states = s.link_states(
        &vp("Inbox.md"),
        &[relative(None), relative(Some("projects/Board.md"))],
    );
    assert_eq!(states[0], LinkState::Missing);
    assert!(
        matches!(&states[1], LinkState::Note { path, .. } if *path == vp("projects/Spec.md")),
        "{states:?}"
    );
}

#[test]
fn r_3_6_96_a_title_mark_carries_its_links_heading_and_text() {
    // R-3.6.96: a title's chip shows the link's own text, else `Title › Heading`, as the editor's.
    let (s, _) = session(&[
        ("Plan.md", PLAN),
        (
            "Inbox.md",
            "# Inbox\n\n- [ ] Read [[Plan#Budget]] and [[Plan|the plan]] #work\n",
        ),
    ]);
    let rows = s
        .query_tasks(&crate::session::api::TaskQuery::Builtin {
            view: crate::session::api::BuiltinView::Inbox,
        })
        .unwrap()
        .tasks
        .unwrap();
    let row = rows.iter().find(|r| r.title.starts_with("Read")).unwrap();
    let marks: Vec<(Option<&str>, Option<&str>)> = row
        .title_marks
        .iter()
        .map(|m| (m.heading.as_deref(), m.text.as_deref()))
        .collect();
    assert_eq!(
        marks,
        [
            (Some("Budget"), None),
            (None, Some("the plan")),
            (None, None)
        ]
    );
    let json = serde_json::to_value(&row.title_marks[0]).unwrap();
    assert_eq!(json["heading"], "Budget");
    assert!(json.get("text").is_none(), "{json}");
}

#[test]
fn r_3_10_38_a_file_link_is_written_by_its_path() {
    // R-3.10.38, R-3.3.99: `link_for` writes a file as `[[path]]`, its text only when it is
    // not the file's name; a file that isn't there is not found.
    let (mut s, fs) = session(&[]);
    fs.write_atomic(&vp("attachments/Floor plan.pdf"), b"pdf")
        .unwrap();
    s.reload().unwrap();
    let from = vp("Inbox.md");
    let file = LinkTo::File {
        path: vp("attachments/Floor plan.pdf"),
    };
    assert_eq!(
        s.link_for(&from, &file, None, false).unwrap(),
        "[[attachments/Floor plan.pdf]]"
    );
    assert_eq!(
        s.link_for(&from, &file, Some("Floor plan.pdf"), false)
            .unwrap(),
        "[[attachments/Floor plan.pdf]]"
    );
    assert_eq!(
        s.link_for(&from, &file, Some("Plan"), false).unwrap(),
        "[[attachments/Floor plan.pdf|Plan]]"
    );
    let gone = LinkTo::File {
        path: vp("attachments/gone.pdf"),
    };
    assert_eq!(
        s.link_for(&from, &gone, None, false).unwrap_err().code,
        "notFound"
    );
}

/// The owner, 2026-12-09: `[[` suggestions felt slow on a large vault. What one key of a title
/// typed after `[[` costs the core (`suggest` for notes and headings from a long note, as the
/// editor asks, and `[[@` for tasks), on a vault the shape of app/scripts/perfVault.ts: 2,000
/// notes with titles and text from a small vocabulary (so a word's first letters match many
/// notes), 5,000 tasks and three notes of 2,000 lines with a heading every 20. Each prefix of
/// "quarterly" is timed, the best of 5 warm runs (`test_support::bench`); the budget is
/// R-3.6.154's 16 ms for a key's own work, within the 100 ms a suggestion list has.
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_2_24_suggestions_per_key_on_a_large_vault() {
    use std::fmt::Write as _;
    use std::time::Duration;
    const WORDS: [&str; 20] = [
        "quarterly",
        "planning",
        "review",
        "northern",
        "region",
        "supplier",
        "onboarding",
        "retrospective",
        "budget",
        "forecast",
        "hiring",
        "roadmap",
        "migration",
        "customer",
        "research",
        "interview",
        "workshop",
        "architecture",
        "decision",
        "record",
    ];
    let word = |i: usize| WORDS[i % WORDS.len()];
    let (mut s, fs) = session(&[]);
    let mut task = 0usize;
    for i in 0..2_000 {
        let title = format!("{} {} {} {i}", word(i * 7 + 3), word(i / 3), word(i * 11));
        let mut text = format!(
            "# {title}\n\nNotes on the {} {} and the {} for [[{} {} {} {}]].\n\n",
            word(i),
            word(i + 5),
            word(i * 3),
            word((i + 1) * 7 + 3),
            word((i + 1) / 3),
            word((i + 1) * 11),
            i + 1
        );
        for _ in 0..(if i < 1_000 { 3 } else { 2 }) {
            task += 1;
            let _ = writeln!(
                text,
                "- [ ] {} the {} {} #{} @due(2026-12-{:02})",
                word(task),
                word(task * 3 + 1),
                task,
                word(task * 5),
                1 + task % 28
            );
        }
        fs.write_atomic(
            &vp(&format!("Area {}/Folder {}/{title}.md", i % 12, i % 7)),
            text.as_bytes(),
        )
        .unwrap();
    }
    for l in 0..3 {
        let mut text = format!("# Long note {l}\n\n");
        for line in 0..2_000 {
            if line % 20 == 0 {
                let _ = writeln!(text, "## {} {} {line}", word(line + l), word(line / 20));
            } else {
                let _ = writeln!(
                    text,
                    "A line about the {} {} and the {}.",
                    word(line),
                    word(line * 3),
                    word(line * 7)
                );
            }
        }
        fs.write_atomic(&vp(&format!("Long {l}.md")), text.as_bytes())
            .unwrap();
    }
    s.reload().unwrap();
    assert!(task >= 5_000);
    let from = vp("Long 0.md");
    let prefixes: Vec<String> = (1..="quarterly".len())
        .map(|n| "quarterly"[..n].to_owned())
        .collect();
    let notes = test_support::bench::first_and_best_of(
        "[[ suggestions (notes, headings) for",
        &prefixes,
        5,
        |text| {
            let hits = s.suggest(
                text,
                &[SearchKind::Notes, SearchKind::Headings],
                Some(&from),
            );
            assert!(!hits.is_empty(), "{text}");
            (hits.len(), hits.first().map(|h| h.label.clone()))
        },
    );
    // What a list shows (R-3.2.24): the first hits, the same as the whole answer's first.
    let kinds = [SearchKind::Notes, SearchKind::Headings];
    for text in &prefixes {
        let all = s.suggest(text, &kinds, Some(&from));
        let first = s.suggest_at_most(text, &kinds, Some(&from), Some(50));
        assert_eq!(first[..], all[..50.min(all.len())], "{text}");
    }
    let shown = test_support::bench::first_and_best_of(
        "[[ suggestions (notes, headings), the first 50, for",
        &prefixes,
        5,
        |text| s.suggest_at_most(text, &kinds, Some(&from), Some(50)).len(),
    );
    let tasks = test_support::bench::first_and_best_of(
        "[[@ suggestions (tasks) for",
        &prefixes,
        5,
        |text| {
            let hits = s.suggest(text, &[SearchKind::Tasks], Some(&from));
            (hits.len(), hits.first().map(|h| h.label.clone()))
        },
    );
    eprintln!(
        "perf: [[ suggestions per key: notes and headings {notes:?} (the first 50: {shown:?}), tasks {tasks:?}"
    );
    test_support::bench::within(
        "[[ suggestions per key",
        notes.warm,
        Duration::from_millis(16),
    );
    test_support::bench::within(
        "[[@ suggestions per key",
        tasks.warm,
        Duration::from_millis(16),
    );
}

#[test]
fn r_3_6_166_linked_from_leaves_out_a_notes_links_to_itself() {
    // Regression: a note's "Linked from" listed its own links to its headings (`[[#Budget]]`,
    // `[[Plan#Budget]]`) and to itself, which the graph already counts for nothing (02 "The
    // graph"). Other notes' links, and the note's tasks' links from elsewhere, stay.
    let (s, _) = session(&[
        (
            "Plan.md",
            "# Plan\n\nSee [[#Budget]], [[Plan#Budget]] and [[Plan]].\n\n- [ ] Book it, see [[Plan]]\n\n## Budget\n\nTen.\n",
        ),
        (
            "Work/Notes.md",
            "# Notes\n\nFrom [[Plan#Budget]] and [[Plan]].\n\nAgain [[Plan]].\n",
        ),
    ]);
    let back = s.backlinks(&vp("Plan.md"));
    assert_eq!(
        back.iter().map(|b| b.path.clone()).collect::<Vec<_>>(),
        [vp("Work/Notes.md"), vp("Work/Notes.md")],
        "{back:?}"
    );
    // One entry per line: two links on line 3 are one entry, line 5 another.
    assert_eq!(back.iter().map(|b| b.line).collect::<Vec<_>>(), [3, 5]);
    // The index's backlinks (MCP `backlinks`, R-3.2.23) keep every link that resolves here.
    let all = s
        .index()
        .backlinks(&crate::index::BacklinkTarget::Note(vp("Plan.md")));
    assert!(
        all.iter().filter(|b| b.source == vp("Plan.md")).count() >= 2,
        "{all:?}"
    );
}
