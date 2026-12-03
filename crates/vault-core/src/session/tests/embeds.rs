// SPDX-License-Identifier: AGPL-3.0-or-later
//! Note embeds (R-3.10.40, R-3.6.106): what `embed` draws, its section cut, its limits, and
//! that over any link graph it ends, stays within its depth, cuts every cycle and is
//! deterministic.

use std::time::Instant;

use proptest::prelude::*;

use super::*;
use crate::model::{LinkKind, LinkSyntax};
use crate::session::api::{Embed, LinkQuery, LinkState, NoteEmbed};
use crate::session::{EMBED_DEPTH, EMBED_LINES, EMBED_NOTES};

fn embed_link(target: &str, heading: Option<&str>) -> LinkQuery {
    LinkQuery {
        kind: LinkKind::Embed,
        syntax: LinkSyntax::Wiki,
        target: target.into(),
        heading: heading.map(str::to_owned),
        from: None,
    }
}

fn host() -> VaultPath {
    vp("Host.md")
}

fn drawn(e: &Embed) -> &NoteEmbed {
    match e {
        Embed::Note(n) => n,
        other => panic!("not drawn: {other:?}"),
    }
}

const PLAN: &str = "---\ntags: [x]\n---\n# Plan\n\nIntro line.\n\n## Goals\n\nShip it.\n\n### Detail\n\nSmall print.\n\n## Risks\n\nNone yet.\n";

#[test]
fn r_3_10_40_a_whole_note_draws_without_its_frontmatter_and_title() {
    let (s, _) = session(&[("Plan.md", PLAN)]);
    let e = s.embed(&host(), &embed_link("Plan", None));
    let n = drawn(&e);
    assert_eq!(n.path, vp("Plan.md"));
    assert_eq!(n.title, "Plan");
    assert_eq!(n.heading, None);
    assert_eq!(n.line, None);
    assert_eq!(n.start_line, 6);
    assert!(n.text.starts_with("Intro line.\n"), "{:?}", n.text);
    assert!(n.text.ends_with("None yet.\n"));
    assert!(!n.truncated);
    assert_eq!(n.parsed.path, vp("Plan.md"));
    assert_eq!(n.parsed.headings.len(), 3);
}

#[test]
fn r_3_10_40_a_title_after_other_text_stays_in_the_text() {
    let (s, _) = session(&[("Odd.md", "Before.\n\n# Odd\n\nAfter.\n")]);
    let e = s.embed(&host(), &embed_link("Odd", None));
    assert_eq!(drawn(&e).text, "Before.\n\n# Odd\n\nAfter.\n");
    assert_eq!(drawn(&e).start_line, 1);
}

#[test]
fn r_3_10_40_a_section_runs_to_the_next_heading_of_its_level_ignoring_case() {
    let (s, _) = session(&[("Plan.md", PLAN)]);
    let e = s.embed(&host(), &embed_link("Plan", Some("goals")));
    let n = drawn(&e);
    // The heading as the note writes it, its line for "Open"; a deeper heading stays inside.
    assert_eq!(n.heading.as_deref(), Some("Goals"));
    assert_eq!(n.line, Some(8));
    assert_eq!(n.start_line, 10);
    assert_eq!(n.text, "Ship it.\n\n### Detail\n\nSmall print.\n");
    // The last section runs to the end; a deeper one to the next of its level or higher.
    let risks = s.embed(&host(), &embed_link("Plan", Some("Risks")));
    assert_eq!(drawn(&risks).text, "None yet.\n");
    let detail = s.embed(&host(), &embed_link("Plan", Some("Detail")));
    assert_eq!(drawn(&detail).text, "Small print.\n");
}

#[test]
fn r_3_10_40_missing_notes_headings_and_files() {
    let (s, _) = session(&[("Plan.md", PLAN)]);
    assert_eq!(
        s.embed(&host(), &embed_link("Nowhere", None)),
        Embed::Missing
    );
    assert_eq!(
        s.embed(&host(), &embed_link("Plan", Some("Budget"))),
        Embed::MissingHeading {
            path: vp("Plan.md"),
            title: "Plan".into(),
            heading: "Budget".into(),
        }
    );
    // An empty section draws empty, not missing.
    let (mut s, fs) = session(&[("A.md", "# A\n\n## Empty\n## Next\n\nx\n")]);
    fs.write_atomic(&vp("map.png"), b"png").unwrap();
    s.reload().unwrap();
    let e = s.embed(&host(), &embed_link("A", Some("Empty")));
    assert_eq!(drawn(&e).text, "");
    // A file is drawn as a file embed is.
    assert_eq!(
        s.embed(&host(), &embed_link("map.png", None)),
        Embed::File {
            path: vp("map.png")
        }
    );
}

#[test]
fn r_3_10_40_links_in_an_embed_resolve_from_the_embedded_note() {
    let (s, _) = session(&[
        (
            "projects/Spec.md",
            "# Spec\n\nSee [the plan](Plan.md) and [[Gone]].\n",
        ),
        ("projects/Plan.md", "# Plan in projects\n"),
        ("Plan.md", "# Plan\n"),
    ]);
    let e = s.embed(&host(), &embed_link("Spec", None));
    let n = drawn(&e);
    assert_eq!(n.link_states.len(), n.parsed.links.len());
    assert!(
        matches!(&n.link_states[0], LinkState::Note { path, .. } if *path == vp("projects/Plan.md")),
        "{:?}",
        n.link_states
    );
    assert_eq!(n.link_states[1], LinkState::Missing);
}

#[test]
fn r_3_10_40_an_embed_draws_at_most_its_line_limit() {
    let body = (1..=400)
        .map(|i| format!("Line {i}\n"))
        .collect::<Vec<_>>()
        .concat();
    let (s, _) = session(&[("Long.md", &format!("# Long\n\n{body}"))]);
    let e = s.embed(&host(), &embed_link("Long", None));
    let n = drawn(&e);
    assert!(n.truncated);
    assert_eq!(n.text.lines().count(), EMBED_LINES);
    assert_eq!(n.text.lines().last(), Some("Line 300"));
}

#[test]
fn r_3_10_40_nested_embeds_draw_to_a_depth_of_three() {
    let (s, _) = session(&[
        ("A.md", "# A\n\n![[B]]\n"),
        ("B.md", "# B\n\n  ![[C]]  \n"),
        ("C.md", "# C\n\n![[D]]\n"),
        ("D.md", "# D\n\nbottom\n"),
    ]);
    let a = s.embed(&host(), &embed_link("A", None));
    let b = &drawn(&a).embeds[0];
    assert_eq!(b.line, 1);
    let c = &drawn(&b.embed).embeds[0];
    assert_eq!(
        drawn(&c.embed).embeds[0].embed,
        Embed::TooDeep {
            path: vp("D.md"),
            title: "D".into()
        }
    );
}

#[test]
fn r_3_10_40_cycles_and_self_embeds_draw_as_links() {
    let (s, _) = session(&[
        ("A.md", "# A\n\n![[B]]\n"),
        ("B.md", "# B\n\n![[A#Part]]\n"),
        ("Host.md", "# Host\n\n![[Host]]\n"),
    ]);
    let a = s.embed(&host(), &embed_link("A", None));
    let b = &drawn(&a).embeds[0].embed;
    assert_eq!(
        drawn(b).embeds[0].embed,
        Embed::Cycle {
            path: vp("A.md"),
            title: "A".into()
        }
    );
    assert_eq!(
        s.embed(&host(), &embed_link("Host", None)),
        Embed::Cycle {
            path: host(),
            title: "Host".into()
        }
    );
}

#[test]
fn r_3_10_40_only_embeds_alone_on_their_line_draw_inside() {
    let (mut s, fs) = session(&[
        (
            "A.md",
            "# A\n\nSee ![[B]] here.\n- ![[B]]\n![[B]]\n![[pic.png]]\n",
        ),
        ("B.md", "# B\n\nb\n"),
    ]);
    fs.write_atomic(&vp("pic.png"), b"png").unwrap();
    s.reload().unwrap();
    let a = s.embed(&host(), &embed_link("A", None));
    let lines: Vec<u32> = drawn(&a).embeds.iter().map(|e| e.line).collect();
    // The sentence's and the list item's embeds are links; the file draws as a file.
    assert_eq!(lines, vec![3]);
}

#[test]
fn r_3_10_40_one_embed_draws_at_most_its_budget_of_notes() {
    let mut files: Vec<(String, String)> = (0..60)
        .map(|i| (format!("N{i}.md"), format!("# N{i}\n\nn\n")))
        .collect();
    let many = (0..60)
        .map(|i| format!("![[N{i}]]\n"))
        .collect::<Vec<_>>()
        .concat();
    files.push(("Many.md".into(), format!("# Many\n\n{many}")));
    let (s, _) = session(&borrowed(&files));
    let e = s.embed(&host(), &embed_link("Many", None));
    let inside = &drawn(&e).embeds;
    assert_eq!(inside.len(), 60);
    let drawn_count = inside
        .iter()
        .filter(|x| matches!(x.embed, Embed::Note(_)))
        .count();
    // The embed itself counts: 49 more notes, then links.
    assert_eq!(drawn_count, EMBED_NOTES - 1);
    assert!(matches!(inside[59].embed, Embed::Limit { .. }));
}

#[test]
fn r_3_10_40_an_embed_follows_its_note() {
    let (mut s, _) = session(&[("B.md", "# B\n\nold\n")]);
    assert_eq!(
        drawn(&s.embed(&host(), &embed_link("B", None))).text,
        "old\n"
    );
    let hash = s.read_note(&vp("B.md")).unwrap().hash;
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("B.md"),
            expected: Some(hash),
            text: "# B\n\nnew\n".into(),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(
        drawn(&s.embed(&host(), &embed_link("B", None))).text,
        "new\n"
    );
}

#[test]
fn r_3_10_40_the_embed_json_is_the_app_shape() {
    let (s, _) = session(&[("A.md", "# A\n\n![[B]]\n"), ("B.md", "# B\n\nb\n")]);
    let v = serde_json::to_value(s.embed(&host(), &embed_link("A", None))).unwrap();
    assert_eq!(v["kind"], "note");
    assert_eq!(v["path"], "A.md");
    assert_eq!(v["start_line"], 3);
    assert_eq!(v["truncated"], false);
    assert_eq!(v["embeds"][0]["line"], 1);
    assert_eq!(v["embeds"][0]["embed"]["kind"], "note");
    assert_eq!(v["embeds"][0]["embed"]["text"], "b\n");
    assert!(v["parsed"]["links"].is_array());
    let missing = serde_json::to_value(Embed::Missing).unwrap();
    assert_eq!(missing, serde_json::json!({ "kind": "missing" }));
    let deep = serde_json::to_value(Embed::TooDeep {
        path: vp("D.md"),
        title: "D".into(),
    })
    .unwrap();
    assert_eq!(deep["kind"], "too_deep");
}

#[test]
fn r_3_10_40_many_large_embeds_stay_fast() {
    // R-3.10.40, R-3.6.106: a note of 50 embeds, each of a 300-line note with formulas, links
    // and a task, resolves in 50 ms in all, each embed far inside a frame (16 ms; about 7 ms for
    // all 50 in a release build), 20 times that in a debug build.
    let slack: u32 = if cfg!(debug_assertions) { 20 } else { 1 };
    let body: String = (0..300)
        .map(|i| match i % 3 {
            0 => format!("- [ ] Task {i} [[N{}]]\n", (i + 1) % 50),
            1 => format!("A formula $x^{i}$ and **bold**.\n"),
            _ => format!("Plain line {i}.\n"),
        })
        .collect();
    let notes: Vec<(String, String)> = (0..50)
        .map(|i| (format!("N{i}.md"), format!("# N{i}\n\n{body}")))
        .collect();
    let (s, _) = session(&borrowed(&notes));
    let t0 = Instant::now();
    for i in 0..50 {
        let e = s.embed(&host(), &embed_link(&format!("N{i}"), None));
        assert_eq!(drawn(&e).text.lines().count(), 300);
    }
    let ms = t0.elapsed().as_millis();
    assert!(ms < u128::from(50 * slack), "{ms} ms for 50 embeds");
}

/// Every embed below `e`, with the notes above it (outermost first).
fn walk<'e>(e: &'e Embed, above: &mut Vec<VaultPath>, out: &mut Vec<(&'e Embed, Vec<VaultPath>)>) {
    out.push((e, above.clone()));
    if let Embed::Note(n) = e {
        above.push(n.path.clone());
        for inner in &n.embeds {
            walk(&inner.embed, above, out);
        }
        above.pop();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// R-3.10.40: over any graph of notes embedding notes (and their sections, and themselves),
    /// `embed` ends, draws no note deeper than three, never draws a note inside itself, cuts
    /// every cycle and every deeper embed as a link, and gives the same answer twice.
    #[test]
    fn r_3_10_40_embeds_over_any_link_graph_end_and_cut_every_cycle(
        edges in proptest::collection::vec(proptest::collection::vec((0..6usize, proptest::bool::ANY), 0..4), 1..7),
        start in 0..6usize,
    ) {
        let n = edges.len();
        let files: Vec<(String, String)> = edges
            .iter()
            .enumerate()
            .map(|(i, out)| {
                let lines: String = out
                    .iter()
                    .map(|(to, section)| {
                        let to = to % n;
                        if *section { format!("![[N{to}#Part]]\n") } else { format!("![[N{to}]]\n") }
                    })
                    .collect();
                (format!("N{i}.md"), format!("# N{i}\n\n## Part\n\n{lines}"))
            })
            .collect();
        let (s, _) = session(&borrowed(&files));
        let from = vp(&format!("N{}.md", start % n));
        let target = format!("N{}", (start + 1) % n);
        let first = s.embed(&from, &embed_link(&target, None));
        prop_assert_eq!(&first, &s.embed(&from, &embed_link(&target, None)));
        let mut all = Vec::new();
        walk(&first, &mut vec![from.clone()], &mut all);
        prop_assert!(all.len() <= EMBED_NOTES * 4 + 1);
        for (e, above) in all {
            match e {
                Embed::Note(note) => {
                    prop_assert!(above.len() <= EMBED_DEPTH, "drawn at depth {}", above.len());
                    prop_assert!(!above.contains(&note.path), "{} drawn inside itself", note.path);
                }
                Embed::Cycle { path, .. } => prop_assert!(above.contains(path)),
                Embed::TooDeep { path, .. } => {
                    prop_assert_eq!(above.len(), EMBED_DEPTH + 1);
                    prop_assert!(!above.contains(path));
                }
                other => prop_assert!(matches!(other, Embed::Limit { .. }), "{other:?}"),
            }
        }
    }
}
