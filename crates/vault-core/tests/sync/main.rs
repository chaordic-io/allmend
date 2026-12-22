// SPDX-License-Identifier: AGPL-3.0-or-later
//! Property tests of the task-aware 3-way merge (`docs/SPEC.md` R-3.4.1 to R-3.4.16, E13):
//! no text is ever lost, one-sided changes come through byte for byte, disjoint edits merge
//! exactly, symmetrically and idempotently, the winner rules hold per field, recurrence
//! duplicates collapse, and nothing panics on arbitrary text.
#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod model;

use std::fmt::Write as _;

use proptest::prelude::*;
use vault_core::format::{ParsedNote, parse_task_line, render_task_line};
use vault_core::merge::{MergeContext, MergeResult, SideInfo, WinnerRule, merge3, undo3};
use vault_core::paths::VaultPath;

use model::{Names, Who, edit, gen_note};

/// The number of cases: `PROPTEST_CASES` when set (for long exploratory runs), else `n`.
fn cases(n: u32) -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(n)
}

fn ctx(local_at: i64, remote_at: i64) -> MergeContext {
    MergeContext {
        path: VaultPath::new("Inbox.md").unwrap(),
        local: SideInfo {
            actor: "Laptop".into(),
            at: jiff::Timestamp::from_second(1_764_000_000 + local_at).unwrap(),
        },
        remote: SideInfo {
            actor: "Sam's phone".into(),
            at: jiff::Timestamp::from_second(1_764_000_000 + remote_at).unwrap(),
        },
        time_zone: jiff::tz::TimeZone::UTC,
    }
}

fn swapped(c: &MergeContext) -> MergeContext {
    MergeContext {
        local: c.remote.clone(),
        remote: c.local.clone(),
        ..c.clone()
    }
}

/// Lines with their terminators (LF, CRLF or a lone CR).
fn split_keep(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\n' || b[i] == b'\r' {
            let end = if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
                i + 2
            } else {
                i + 1
            };
            out.push(&text[start..end]);
            start = end;
            i = end;
        } else {
            i += 1;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn content(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

/// Task lines in canonical form with sorted token values; other lines as they are.
fn normalise(text: &str) -> String {
    split_keep(text)
        .into_iter()
        .map(|l| {
            let c = content(l);
            match parse_task_line(c) {
                Some(mut tl) => {
                    tl.tokens.sort_by(|a, b| {
                        (a.rank(), &a.key, &a.value).cmp(&(b.rank(), &b.key, &b.value))
                    });
                    format!("{}{}", render_task_line(&tl), &l[c.len()..])
                }
                None => l.to_owned(),
            }
        })
        .collect()
}

/// The texts a quoted callout line can carry for `line`.
fn quoted_forms(result: &str) -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    for l in split_keep(result) {
        let c = content(l);
        set.insert(c.to_owned());
        let t = c.trim_start();
        if let Some(q) = t.strip_prefix("> ") {
            set.insert(q.to_owned());
        }
    }
    set
}

/// Merges `local` and `remote` over `base` in both directions and checks that neither result
/// loses a line either side added (E13); returns the local-first result.
fn merge_both_ways_losing_nothing(
    base: &str,
    local: &str,
    remote: &str,
    c: &MergeContext,
) -> Result<MergeResult, TestCaseError> {
    let r = merge3(base, local, remote, c);
    assert_nothing_lost(base, local, &r)?;
    assert_nothing_lost(base, remote, &r)?;
    let s = merge3(base, remote, local, &swapped(c));
    assert_nothing_lost(base, local, &s)?;
    assert_nothing_lost(base, remote, &s)?;
    Ok(r)
}

/// `s` without a leading byte order mark, which is no part of the first line (R-3.1.4).
fn unmarked(s: &str) -> String {
    s.strip_prefix('\u{FEFF}').unwrap_or(s).to_owned()
}

/// E13: every line `side` added (relative to `base`) survives: verbatim, quoted in a
/// callout, or (for a task line) with its new title words and tokens in the result or in the
/// reported losing values or dropped duplicates.
fn assert_nothing_lost(base: &str, side: &str, r: &MergeResult) -> Result<(), TestCaseError> {
    let (base, side) = (&unmarked(base), &unmarked(side));
    let base_lines: std::collections::HashSet<&str> =
        split_keep(base).into_iter().map(content).collect();
    let base_words: std::collections::HashSet<&str> = base.split_whitespace().collect();
    let forms = quoted_forms(&unmarked(&r.text));
    let lost: String = r
        .resolutions
        .iter()
        .map(|f| f.lost.as_str())
        .chain(r.dropped_duplicates.iter().map(|d| d.text.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    for l in split_keep(side) {
        let c = content(l);
        if c.trim().is_empty()
            || base_lines.contains(c)
            || forms.contains(c)
            || forms.contains(c.trim_start())
        {
            continue;
        }
        if r.dropped_duplicates.iter().any(|d| d.text.contains(c)) {
            continue;
        }
        if let Some(tl) = parse_task_line(c) {
            for w in tl.title.split(' ').filter(|w| !base_words.contains(w)) {
                prop_assert!(
                    r.text.contains(w) || lost.contains(w),
                    "title word {w:?} of {c:?} lost in {:?}",
                    r.text
                );
            }
            for t in &tl.tokens {
                let text = t.text();
                prop_assert!(
                    r.text.contains(&text) || lost.contains(&text) || base.contains(&text),
                    "token {text:?} of {c:?} lost in {:?}",
                    r.text
                );
            }
            continue;
        }
        prop_assert!(false, "line {c:?} lost:\n{}", r.text);
    }
    Ok(())
}

/// A base note and the two sides' edits, built from seeds.
fn history(seed: u64, ls: u64, rs: u64, disjoint: bool) -> (String, String, String, String) {
    let mut names = Names::new(1);
    let base = gen_note(seed, &mut names);
    let mut local = base.clone();
    let mut remote = base.clone();
    let mut ln = Names::new(2);
    let mut rn = Names::new(3);
    edit(&mut local, ls, Who::Local, disjoint, &mut ln);
    edit(&mut remote, rs, Who::Remote, disjoint, &mut rn);
    let mut both = base.clone();
    edit(&mut both, ls, Who::Local, disjoint, &mut Names::new(2));
    edit(&mut both, rs, Who::Remote, disjoint, &mut Names::new(3));
    (
        base.render(),
        local.render(),
        remote.render(),
        both.render(),
    )
}

/// Changes some line terminators, as an editor on another platform would.
fn mix_eols(text: &str, seed: u64) -> String {
    let mut rng = model::Rng::new(seed);
    split_keep(text)
        .into_iter()
        .map(|l| {
            let c = content(l);
            if c.len() < l.len() && rng.chance(15) {
                format!("{c}{}", rng.pick(&["\n", "\r\n"]))
            } else {
                l.to_owned()
            }
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(1500)))]

    /// R-3.4.1: when only one side changed, the result is that side byte for byte.
    #[test]
    fn r_3_4_1_one_side_unchanged(seed: u64, ls: u64, rs: u64, mix: u64) {
        // R-3.4.1
        let (base, local, remote, _) = history(seed, ls, rs, false);
        let local = mix_eols(&local, mix);
        let c = ctx(0, 60);
        prop_assert_eq!(&merge3(&base, &local, &base, &c).text, &local);
        prop_assert_eq!(&merge3(&base, &base, &remote, &c).text, &remote);
        prop_assert_eq!(&merge3(&local, &local, &local, &c).text, &local);
        prop_assert_eq!(&merge3(&base, &remote, &remote, &c).text, &remote);
    }

    /// R-3.4.2, R-3.4.4, R-3.4.9, R-3.4.10, R-3.4.11: edits that touch different blocks and
    /// different task fields merge to exactly the note with both edit sets applied, without a
    /// conflict; the merge is symmetric (convergence: either device merging gives the same
    /// bytes) and re-merging either side into the result changes nothing.
    #[test]
    fn r_3_4_2_disjoint_edits_merge_exactly_symmetrically_and_idempotently(seed: u64, ls: u64, rs: u64, dt in -100i64..100) {
        // R-3.4.2, R-3.4.4, R-3.4.9, R-3.4.10, R-3.4.11
        let (base, local, remote, expected) = history(seed, ls, rs, true);
        let c = ctx(0, dt);
        let r = merge3(&base, &local, &remote, &c);
        prop_assert!(r.conflicts.is_empty(), "conflict in\n{}", r.text);
        prop_assert!(r.resolutions.is_empty());
        prop_assert_eq!(normalise(&r.text), normalise(&expected), "\nbase:\n{}\nlocal:\n{}\nremote:\n{}", base, local, remote);
        let s = merge3(&base, &remote, &local, &swapped(&c));
        prop_assert_eq!(&s.text, &r.text);
        prop_assert_eq!(&merge3(&base, &r.text, &local, &c).text, &r.text);
        prop_assert_eq!(&merge3(&base, &r.text, &remote, &c).text, &r.text);
        assert_nothing_lost(&base, &local, &r)?;
        assert_nothing_lost(&base, &remote, &r)?;
    }

    /// R-3.4.14 (E13): whatever both sides do, no line either side added is lost, and the
    /// result is a note the format reads.
    #[test]
    fn r_3_4_14_no_text_is_lost(seed: u64, ls: u64, rs: u64, mix: u64, dt in -100i64..100, boms in 0u8..8) {
        // R-3.4.14; R-3.1.4: a leading byte order mark on any of the three is merged as a field
        // of its own (a side that added or removed it wins).
        let (base, local, remote, _) = history(seed, ls, rs, false);
        let remote = mix_eols(&remote, mix);
        let with_bom = |s: String, bit: u8| if boms & bit == 0 { s } else { format!("\u{FEFF}{s}") };
        let (base, local, remote) = (with_bom(base, 1), with_bom(local, 2), with_bom(remote, 4));
        let c = ctx(0, dt);
        let r = merge_both_ways_losing_nothing(&base, &local, &remote, &c)?;
        if local != remote && base != remote && base != local {
            let has = |s: &str| s.starts_with('\u{FEFF}');
            let want = if has(&local) == has(&base) { has(&remote) } else { has(&local) };
            prop_assert_eq!(has(&r.text), want, "{:?}", r.text);
        }
        let parsed = ParsedNote::parse(c.path.clone(), r.text.clone());
        prop_assert!(!parsed.lines().is_empty() || unmarked(&r.text).is_empty());
        // Every reported conflict points at a callout line.
        let lines = split_keep(&r.text);
        for k in &r.conflicts {
            let l = lines[usize::try_from(k.line).unwrap() - 1];
            prop_assert!(l.trim_start().starts_with("> [!conflict] Remote version — Sam's phone, "), "{:?}", l);
        }
    }

    /// R-3.4.14 (E13): raw line edits (an agent or `sed` working on the file) on top of
    /// structured ones: still nothing lost, on either merge direction.
    #[test]
    fn r_3_4_14_no_text_is_lost_with_raw_line_edits(seed: u64, ls: u64, rs: u64, la: u64, ra: u64) {
        // R-3.4.14
        let (base, local, remote, _) = history(seed, ls, rs, false);
        let (local, remote) = (model::raw_edit(&local, la), model::raw_edit(&remote, ra));
        let c = ctx(0, 1);
        merge_both_ways_losing_nothing(&base, &local, &remote, &c)?;
    }

    /// R-3.4.16: undoing a change on top of an unchanged head restores the before-version,
    /// and undoing it after later disjoint edits keeps those edits.
    #[test]
    fn r_3_4_16_undo_restores_and_keeps_later_edits(seed: u64, ls: u64, rs: u64) {
        // R-3.4.16
        let (before, after, _, _) = history(seed, ls, rs, true);
        let c = ctx(0, 60);
        prop_assert_eq!(&undo3(&before, &after, &after, &c).text, &before);
        let mut names = Names::new(1);
        let b = gen_note(seed, &mut names);
        let mut head_model = b.clone();
        edit(&mut head_model, ls, Who::Local, true, &mut Names::new(2));
        edit(&mut head_model, rs, Who::Remote, true, &mut Names::new(3));
        let mut only_remote = b.clone();
        edit(&mut only_remote, rs, Who::Remote, true, &mut Names::new(3));
        let r = undo3(&before, &after, &head_model.render(), &c);
        prop_assert!(r.conflicts.is_empty());
        prop_assert_eq!(normalise(&r.text), normalise(&only_remote.render()));
    }

    /// R-3.4.9: a task subtree one side moved unchanged and the other deleted whole stays
    /// deleted, lines under it included: the result is the deleting side, either way round.
    #[test]
    fn r_3_4_9_a_subtree_moved_on_one_side_and_deleted_on_the_other_stays_deleted(seed: u64, pick: proptest::sample::Index) {
        // R-3.4.9
        let mut names = Names::new(1);
        let mut base = gen_note(seed, &mut names).render();
        if !base.ends_with('\n') {
            base.push('\n');
        }
        let lines = split_keep(&base);
        let c = ctx(0, 1);
        let tasks = |text: &str| ParsedNote::parse(c.path.clone(), text.to_owned()).tasks.len();
        let parsed = ParsedNote::parse(c.path.clone(), base.clone());
        let tops: Vec<(usize, usize)> = parsed
            .tasks
            .iter()
            .filter(|t| t.parent.is_none())
            .map(|t| {
                let line = |n: u32| usize::try_from(n).unwrap();
                (line(t.location.line) - 1, line(t.location.last_line))
            })
            .collect();
        if tops.is_empty() {
            return Ok(());
        }
        let (at, end) = tops[pick.index(tops.len())];
        let subtree: String = lines[at..end].concat();
        let rest: String = lines[..at].concat() + &lines[end..].concat();
        let moved = format!("{rest}{subtree}");
        // Lines that occur elsewhere too, or a subtree that lands inside a code block, are not
        // this case.
        if lines[at..end].iter().any(|l| rest.contains(content(l)))
            || moved == base
            || tasks(&moved) != tasks(&base)
        {
            return Ok(());
        }
        for (local, remote) in [(&moved, &rest), (&rest, &moved)] {
            let r = merge3(&base, local, remote, &c);
            prop_assert_eq!(&r.text, &rest, "base:\n{}\nlocal:\n{}\nremote:\n{}", base, local, remote);
            prop_assert!(r.kept_edits.is_empty());
        }
    }

    /// R-3.4.14: arbitrary text never panics, and nothing either side added is lost.
    #[test]
    fn r_3_4_14_never_panics_on_arbitrary_text(
        base in "(-|\\[|\\]| |x|@|\\(|\\)|a|b|#|>|:|---|\\n|\\r|\\t|`|id|t-aaaa|due|p)*",
        local in "(-|\\[|\\]| |x|@|\\(|\\)|a|b|#|>|:|---|\\n|\\r|\\t|`|id|t-aaaa|due|p)*",
        remote in "(-|\\[|\\]| |x|@|\\(|\\)|a|b|#|>|:|---|\\n|\\r|\\t|`|id|t-aaaa|due|p)*",
    ) {
        // R-3.4.14
        let c = ctx(0, 0);
        let r = merge3(&base, &local, &remote, &c);
        assert_nothing_lost(&base, &local, &r)?;
        assert_nothing_lost(&base, &remote, &r)?;
        let _ = undo3(&base, &local, &remote, &c);
    }

    /// R-3.4.14: any Unicode, too.
    #[test]
    fn r_3_4_14_never_panics_on_any_string(base: String, local: String, remote: String) {
        // R-3.4.14
        let r = merge3(&base, &local, &remote, &ctx(5, 0));
        assert_nothing_lost(&base, &local, &r)?;
        assert_nothing_lost(&base, &remote, &r)?;
    }
}

/// `text` without the blank line it starts with, when the merge put one there after a callout
/// (`separated`): Keep mine and Keep theirs remove it with the callout (R-3.6.24; assumed
/// 2026-12-22, not confirmed).
fn without_separator(text: &str, separated: bool) -> &str {
    if !separated {
        return text;
    }
    text.strip_prefix("\r\n")
        .or_else(|| text.strip_prefix('\n'))
        .or_else(|| text.strip_prefix('\r'))
        .unwrap_or(text)
}

/// The start and end (without its terminator) of the line that ends right before `at`.
fn line_before(text: &str, at: usize) -> Option<(usize, usize)> {
    let before = &text[..at];
    let body = before
        .strip_suffix("\r\n")
        .or_else(|| before.strip_suffix('\n'))
        .or_else(|| before.strip_suffix('\r'))?;
    Some((body.rfind(['\n', '\r']).map_or(0, |i| i + 1), body.len()))
}

/// Whether a frontmatter callout's quote is entries of valid YAML whose keys `note`'s valid
/// frontmatter all has: then Keep theirs replaces them and is never refused.
fn quoted_keys_all_present(note: &ParsedNote, quoted: &[String], path: &VaultPath) -> bool {
    let Some(fm) = note.frontmatter.as_ref().filter(|f| f.error.is_none()) else {
        return false;
    };
    let mut yaml = String::from("---\n");
    for q in quoted {
        yaml.push_str(q);
        yaml.push('\n');
    }
    yaml.push_str("---\n");
    let quote = ParsedNote::parse(path.clone(), yaml.clone());
    let Some(qfm) = quote.frontmatter.as_ref().filter(|f| f.error.is_none()) else {
        return false;
    };
    // One line per entry, each a key of the note's frontmatter.
    qfm.keys.len() == quoted.len()
        && qfm.span.end == yaml.len()
        && qfm
            .keys
            .iter()
            .all(|k| fm.keys.iter().any(|n| n.key == k.key))
}

/// R-3.6.24: Keep theirs of `c` (recorded as `k`) in `text` gave `out`: the local side gave way
/// to the quote and nothing else changed but the callout and its separator (`rest` follows).
fn assert_theirs_replaces_only_the_local_side(
    text: &str,
    c: &vault_core::merge::callout::Callout,
    k: &vault_core::merge::ConflictInfo,
    out: &str,
    rest: &str,
) -> Result<(), TestCaseError> {
    use vault_core::merge::ConflictKind;
    prop_assert!(out.ends_with(rest));
    match k.kind {
        // Exactly the local text right before the callout gives way to the quote.
        ConflictKind::Text => {
            let local = c.local_before(text, &k.local).unwrap();
            let want = format!("{}{}{rest}", &text[..local.start], c.unquoted(text));
            prop_assert_eq!(out, want.as_str(), "in\n{}", text);
        }
        // Only the task line above changes, to the quoted one at its indent.
        ConflictKind::Title => {
            let (start, end) = line_before(text, c.span.start).unwrap();
            let line = &text[start..end];
            let indent = &line[..line.len() - line.trim_start().len()];
            let want = format!(
                "{}{indent}{}{}{rest}",
                &text[..start],
                c.quoted[0],
                &text[end..c.span.start]
            );
            prop_assert_eq!(out, want.as_str(), "in\n{}", text);
        }
        ConflictKind::Frontmatter => {
            for q in &c.quoted {
                prop_assert!(
                    out.contains(q.as_str()),
                    "{:?} lost from\n{}\nwhich was\n{}",
                    q,
                    out,
                    text
                );
            }
        }
    }
    Ok(())
}

/// R-3.6.24: checks each choice on each callout the merge wrote into `r.text`: found again at
/// its line with its quote, "mine" removes only it, "both" turns its quote into plain text and
/// keeps the local text, "theirs" (always possible for a title or a text callout whose recorded
/// local text is right before it, and for a frontmatter callout whose quoted keys are all in
/// valid frontmatter) replaces only the local text; every other callout stays, and the result
/// reads as a note that round-trips.
fn assert_each_choice_resolves(r: &MergeResult, path: &VaultPath) -> Result<(), TestCaseError> {
    use vault_core::merge::ConflictKind;
    use vault_core::merge::callout::{Keep, callouts, resolve};
    let text = &r.text;
    let note = ParsedNote::parse(path.clone(), text.clone());
    let found = callouts(&note);
    prop_assert_eq!(found.len(), r.conflicts.len(), "{}", text);
    let shape = |c: &vault_core::merge::callout::Callout| (c.label.clone(), c.quoted.clone());
    for (i, (c, k)) in found.iter().zip(&r.conflicts).enumerate() {
        prop_assert_eq!(c.line, k.line);
        let remote: Vec<&str> = split_keep(&k.remote).into_iter().map(content).collect();
        if k.kind == ConflictKind::Title {
            prop_assert_eq!(&c.quoted, &vec![k.remote.trim_start().to_owned()]);
        } else {
            prop_assert_eq!(&c.quoted, &remote);
        }
        prop_assert!(c.is_written_by(k), "{:?} {:?}", c, k);
        let others: Vec<_> = found
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, o)| shape(o))
            .collect();
        let after = &text[c.span.end..];
        // What follows once the callout is gone with its separator (Keep mine, Keep theirs).
        let rest = without_separator(after, k.separated);
        let fm_resolvable =
            k.kind == ConflictKind::Frontmatter && quoted_keys_all_present(&note, &c.quoted, path);
        for keep in [Keep::Mine, Keep::Both, Keep::Theirs] {
            let out = resolve(text, &note, c, k.kind, keep, Some(k));
            let Ok(out) = out else {
                prop_assert_eq!(keep, Keep::Theirs);
                prop_assert!(
                    (k.kind == ConflictKind::Frontmatter && !fm_resolvable)
                        || (k.kind == ConflictKind::Text
                            && c.local_before(text, &k.local).is_none()),
                    "{:?} refused in\n{}",
                    k.kind,
                    text
                );
                continue;
            };
            let out_note = ParsedNote::parse(path.clone(), out.clone());
            let left: Vec<_> = callouts(&out_note).iter().map(shape).collect();
            prop_assert_eq!(
                &left,
                &others,
                "{:?} of callout {} in\n{}\ngave\n{}",
                keep,
                i,
                text,
                out
            );
            prop_assert_eq!(out_note.source(), out.as_str());
            match keep {
                Keep::Mine => prop_assert_eq!(&out, &format!("{}{rest}", &text[..c.span.start])),
                Keep::Both => {
                    prop_assert!(out.ends_with(after));
                    prop_assert!(out.starts_with(&text[..c.span.start]));
                    let lines: std::collections::HashSet<&str> =
                        split_keep(&out).into_iter().map(content).collect();
                    for q in &c.quoted {
                        let want = if k.kind == ConflictKind::Title {
                            parse_task_line(q)
                                .map_or_else(|| q.clone(), |t| t.title.trim().to_owned())
                        } else {
                            q.clone()
                        };
                        prop_assert!(
                            lines.iter().any(|l| l.contains(want.as_str())),
                            "{:?} ({:?}) lost from\n{}\nwhich was\n{}",
                            want,
                            k.kind,
                            out,
                            text
                        );
                    }
                }
                Keep::Theirs => assert_theirs_replaces_only_the_local_side(text, c, k, &out, rest)?,
            }
        }
        if k.kind == ConflictKind::Title
            || c.local_before(text, &k.local).is_some()
            || fm_resolvable
        {
            prop_assert!(
                resolve(text, &note, c, k.kind, Keep::Theirs, Some(k)).is_ok(),
                "{}",
                text
            );
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(1000)))]

    /// R-3.6.24, R-3.4.13, R-3.4.14: every callout the merge writes resolves by each choice
    /// as it says, touching nothing else, and "both" loses neither side's text.
    #[test]
    fn r_3_6_24_every_callout_resolves_by_each_choice(seed: u64, ls: u64, rs: u64, mix: u64, dt in -100i64..100) {
        // R-3.6.24
        let (base, local, remote, _) = history(seed, ls, rs, false);
        let remote = mix_eols(&remote, mix);
        let c = ctx(0, dt);
        assert_each_choice_resolves(&merge3(&base, &local, &remote, &c), &c.path)?;
    }

    /// R-3.6.24 with raw line edits on both sides (an agent or `sed` working on the file).
    #[test]
    fn r_3_6_24_every_callout_resolves_after_raw_line_edits(seed: u64, ls: u64, rs: u64, la: u64, ra: u64) {
        // R-3.6.24
        let (base, local, remote, _) = history(seed, ls, rs, false);
        let (local, remote) = (model::raw_edit(&local, la), model::raw_edit(&remote, ra));
        let c = ctx(0, 1);
        assert_each_choice_resolves(&merge3(&base, &local, &remote, &c), &c.path)?;
    }
}

/// A note of frontmatter keys and tasks; one side deletes some of them, the other edits some
/// (`edited`) and inserts new ones before any of them or at the end of the frontmatter or the
/// tasks (`inserted`, one slot per item and one per end). Returns the base, the deleting side
/// and the other side.
fn deletions_beside_insertions(
    keys: usize,
    tasks: usize,
    deleted: &[bool],
    edited: &[bool],
    inserted: &[bool],
) -> (String, String, String) {
    let item = |i: usize, edit: bool| {
        if i < keys {
            format!("k{i}: {}\n", if edit { 2 } else { 1 })
        } else {
            let t = i - keys;
            format!(
                "- [{}] task {t} @id(t-{t:04})\n",
                if edit { 'x' } else { ' ' }
            )
        }
    };
    let (mut base, mut del, mut other) = (String::new(), String::new(), String::new());
    // Slots 0..=keys are in the frontmatter, keys + 1..=keys + tasks + 1 in the body; item i
    // follows slot i (keys) or slot i + 1 (tasks).
    for (slot, &insert) in inserted.iter().enumerate().take(keys + tasks + 2) {
        if slot == 0 || slot == keys + 1 {
            for s in [&mut base, &mut del, &mut other] {
                s.push_str("---\n");
            }
        }
        if insert {
            if slot <= keys {
                let _ = writeln!(other, "n{slot}: 1");
            } else {
                let _ = writeln!(other, "- [ ] new {slot} @id(t-n{slot:03})");
            }
        }
        let i = if slot <= keys { slot } else { slot - 1 };
        if slot == keys || i >= keys + tasks {
            continue;
        }
        base.push_str(&item(i, false));
        if !deleted[i] {
            del.push_str(&item(i, false));
        }
        other.push_str(&item(i, edited[i]));
    }
    (base, del, other)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(500)))]

    /// R-3.4.9, R-3.4.11 (E13): a task or frontmatter key one side deleted stays deleted
    /// unless the other side edited it, also when the other side inserts right next to it;
    /// everything the other side inserted or edited is kept.
    #[test]
    fn r_3_4_9_untouched_deletions_stand_beside_insertions(
        keys in 0usize..4,
        tasks in 0usize..5,
        deleted in proptest::collection::vec(any::<bool>(), 9),
        edited in proptest::collection::vec(any::<bool>(), 9),
        inserted in proptest::collection::vec(any::<bool>(), 9),
        local_deletes: bool,
    ) {
        // R-3.4.9, R-3.4.11
        let (base, del, other) = deletions_beside_insertions(keys, tasks, &deleted, &edited, &inserted);
        let c = ctx(0, 60);
        let (local, remote, c) = if local_deletes { (&del, &other, c) } else { (&other, &del, swapped(&c)) };
        let r = merge3(&base, local, remote, &c);
        let has = |line: &str| r.text.lines().any(|l| l == line.trim_end());
        for i in 0..keys + tasks {
            let gone = deleted[i] && !edited[i];
            let (plain, changed) = if i < keys {
                (format!("k{i}: 1\n"), format!("k{i}: 2\n"))
            } else {
                let t = i - keys;
                (format!("- [ ] task {t} @id(t-{t:04})\n"), format!("- [x] task {t} @id(t-{t:04})\n"))
            };
            let line = if edited[i] { &changed } else { &plain };
            prop_assert_eq!(has(line), !gone, "item {} in\nbase:\n{}\nlocal:\n{}\nremote:\n{}\nresult:\n{}", i, base, local, remote, r.text);
        }
        for l in other.lines().filter(|l| l.starts_with('n') || l.contains("@id(t-n")) {
            prop_assert!(has(l), "inserted {:?} lost in\n{}", l, r.text);
        }
        prop_assert!(r.conflicts.is_empty(), "conflict in\n{}", r.text);
    }
}

const DATES: [&str; 5] = [
    "2026-11-20",
    "2026-11-25",
    "2026-11-28",
    "2026-12-01",
    "2026-12-01T09:30",
];

fn opt_date() -> impl Strategy<Value = Option<&'static str>> {
    proptest::option::of(proptest::sample::select(&DATES[..]))
}

/// A priority level, or none (R-3.1.18).
fn opt_level() -> impl Strategy<Value = Option<&'static str>> {
    proptest::option::of(proptest::sample::select(&["high", "medium", "low"][..]))
}

/// An in-between status, or none (R-3.1.65).
fn opt_state() -> impl Strategy<Value = Option<&'static str>> {
    proptest::option::of(proptest::sample::select(
        &["In progress", "Blocked", "Waiting"][..],
    ))
}

fn line(
    status: char,
    state: Option<&str>,
    due: Option<&str>,
    p: Option<&str>,
    done: Option<&str>,
) -> String {
    let mut s = format!("- [{status}] Task @id(t-aaaa)");
    if let Some(st) = state {
        let _ = write!(s, " @status({st})");
    }
    if let Some(d) = due {
        let _ = write!(s, " @due({d})");
    }
    if let Some(p) = p {
        let _ = write!(s, " @p({p})");
    }
    if let Some(d) = done {
        let _ = write!(s, " @done({d})");
    }
    s.push('\n');
    s
}

/// The value 3-way rules expect for one scalar field.
fn expect<T: PartialEq + Clone + Ord>(b: &T, l: &T, r: &T, local_later: Option<bool>) -> T {
    if l == r || r == b {
        l.clone()
    } else if l == b {
        r.clone()
    } else {
        match local_later {
            Some(true) => l.clone(),
            Some(false) => r.clone(),
            None => l.clone().max(r.clone()),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(3000)))]

    /// R-3.4.5, R-3.4.6: per field, one-sided changes are taken; a due-date, priority or status clash
    /// goes to the later edit (ties to the higher value, the same on both devices) and the
    /// losing value is reported; a completion clash goes to the closed task, then to the later
    /// `@done`.
    #[test]
    fn r_3_4_5_and_6_winner_rules_per_field(
        bd in opt_date(), ld in opt_date(), rd in opt_date(),
        bp in opt_level(), lp in opt_level(), rp in opt_level(),
        bst in opt_state(), lst in opt_state(), rst in opt_state(),
        bs in proptest::sample::select(&[' ', 'x'][..]), ls in proptest::sample::select(&[' ', 'x'][..]), rs in proptest::sample::select(&[' ', 'x'][..]),
        bdone in proptest::sample::select(&DATES[..3]), ldone in proptest::sample::select(&DATES[..3]), rdone in proptest::sample::select(&DATES[..3]),
        dt in -2i64..3,
    ) {
        // R-3.4.5, R-3.4.6
        let done = |s: char, d: &'static str| (s == 'x').then_some(d);
        let base = line(bs, bst, bd, bp, done(bs, bdone));
        let local = line(ls, lst, ld, lp, done(ls, ldone));
        let remote = line(rs, rst, rd, rp, done(rs, rdone));
        let c = ctx(dt, 0);
        let r = merge3(&base, &local, &remote, &c);
        let later = match dt.cmp(&0) {
            std::cmp::Ordering::Greater => Some(true),
            std::cmp::Ordering::Less => Some(false),
            std::cmp::Ordering::Equal => None,
        };
        prop_assert!(r.conflicts.is_empty());
        let parsed = ParsedNote::parse(c.path.clone(), r.text.clone());
        prop_assert_eq!(parsed.tasks.len(), 1);
        let t = &parsed.tasks[0];
        let val = |k: &str| t.token(k).and_then(|x| x.value.clone());
        // `None` sorts below any value, as the empty token text does in the tie-break.
        let due = val("due");
        prop_assert_eq!(due.as_deref(), expect(&bd, &ld, &rd, later));
        let p = val("p");
        prop_assert_eq!(p.as_deref(), expect(&bp, &lp, &rp, later));
        // `@status` is single-valued like `@due` (R-3.4.6).
        let state = val("status");
        prop_assert_eq!(state.as_deref(), expect(&bst, &lst, &rst, later));
        let comp = |s: char, d: &'static str| (s, done(s, d));
        let (bc, lc, rc) = (comp(bs, bdone), comp(ls, ldone), comp(rs, rdone));
        let want = if lc == rc || rc == bc {
            lc
        } else if lc == bc {
            rc
        } else if (lc.0 == 'x') != (rc.0 == 'x') {
            if lc.0 == 'x' { lc } else { rc }
        } else if lc.1 != rc.1 {
            // Both done on different days: the later `@done`.
            lc.max(rc)
        } else {
            unreachable!()
        };
        let done_value = val("done");
        prop_assert_eq!((t.status.marker(), done_value.as_deref()), want);
        for f in &r.resolutions {
            prop_assert!(!f.lost.is_empty() || !f.kept.is_empty());
            if f.field == "status" {
                prop_assert!(matches!(f.rule, WinnerRule::CompletionOverReopen | WinnerRule::LaterDone));
            } else {
                prop_assert_eq!(f.rule, WinnerRule::LaterEdit);
            }
        }
        // The same outcome whichever device merges.
        prop_assert_eq!(&merge3(&base, &remote, &local, &swapped(&c)).text, &r.text);
    }

    /// R-3.4.12: two devices completing the same recurring task each create the next
    /// occurrence; the merge keeps the one with the lowest id, wherever each was inserted.
    #[test]
    fn r_3_4_12_recurrence_duplicates_collapse(
        a in 0x1000u32..0xffff, b in 0x1000u32..0xffff,
        lpos in 0usize..3, rpos in 0usize..3, other in "[a-z]{1,8}",
    ) {
        // R-3.4.12
        prop_assume!(a != b);
        let rows = vec![
            "- [ ] Water plants @every(week) @id(t-0001)\n".to_owned(),
            format!("- [ ] {other} @id(t-0002)\n"),
            "- [ ] Send invoice @id(t-0003)\n".to_owned(),
        ];
        let base: String = rows.concat();
        let completed = "- [x] Water plants @every(week) @done(2026-11-25) @id(t-0001)\n";
        let side = |id: u32, pos: usize| {
            let mut r = rows.clone();
            r[0] = completed.to_owned();
            r.insert(pos + 1, format!("- [ ] Water plants @every(week) @prev(t-0001) @id(t-{id:x})\n"));
            r.concat()
        };
        let (local, remote) = (side(a, lpos), side(b, rpos));
        let r = merge3(&base, &local, &remote, &ctx(0, 1));
        let parsed = ParsedNote::parse(VaultPath::new("n.md").unwrap(), r.text.clone());
        let next: Vec<String> = parsed
            .tasks
            .iter()
            .filter(|t| t.prev().is_some())
            .map(|t| t.id().unwrap().to_string())
            .collect();
        prop_assert_eq!(next, vec![format!("t-{:x}", a.min(b))]);
        prop_assert_eq!(r.dropped_duplicates.len(), 1);
        prop_assert!(r.conflicts.is_empty());
        prop_assert_eq!(parsed.tasks.len(), 4);
    }
}
