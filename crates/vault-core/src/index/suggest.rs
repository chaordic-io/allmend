// SPDX-License-Identifier: AGPL-3.0-or-later
//! The order of the suggestion search's notes (R-3.2.24; docs/decisions/2026-12-08-link-
//! suggestions-put-title-matches-first-and-leave-out-the-n.md): the notes whose title starts
//! with the typed words, then those whose title has them all, then the ones that match only in
//! the body; a title of fewer words, then a shorter one, before the others; path order last.
//! The note a link is being written in is left out. The matching is the index's own
//! ([`Index::search`]); this only orders and filters what it found.

use super::{Index, SearchHit, SearchKind};
use crate::paths::VaultPath;
use crate::search::words::split;

/// How a note's title matches the typed words, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TitleMatch {
    /// The title's first words are the typed ones, and the last typed word starts the next.
    Starts,
    /// Every typed word starts a word of the title.
    Has,
    /// The note matched in its body only.
    Body,
}

/// The words of `text` as the suggestion search compares them (NFC lower case).
fn folded(text: &str) -> Vec<String> {
    split(text).into_iter().map(|w| w.norm).collect()
}

fn title_match(wanted: &[String], title: &[String]) -> TitleMatch {
    let Some((last, first)) = wanted.split_last() else {
        return TitleMatch::Body;
    };
    let starts = title.len() >= wanted.len()
        && title.iter().zip(first).all(|(t, w)| t == w)
        && title[first.len()].starts_with(last.as_str());
    if starts {
        TitleMatch::Starts
    } else if wanted
        .iter()
        .all(|w| title.iter().any(|t| t.starts_with(w.as_str())))
    {
        TitleMatch::Has
    } else {
        TitleMatch::Body
    }
}

/// What a hit sorts by, before its path.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    title: TitleMatch,
    /// The title's words, then its characters: none for a body match, which keeps path order.
    length: Option<(usize, usize)>,
}

fn rank(wanted: &[String], hit: &SearchHit) -> Rank {
    let words = folded(&hit.title);
    let title = title_match(wanted, &words);
    let length = (title != TitleMatch::Body).then(|| (words.len(), hit.title.chars().count()));
    Rank { title, length }
}

/// `hits` (notes the search for `text` found) ordered as R-3.2.24 ranks the suggestion
/// search's notes. A permutation of `hits`, the same for them in any order.
pub(crate) fn rank_notes(text: &str, hits: Vec<SearchHit>) -> Vec<SearchHit> {
    let wanted = folded(text);
    let mut keyed: Vec<(Rank, SearchHit)> =
        hits.into_iter().map(|h| (rank(&wanted, &h), h)).collect();
    keyed.sort_by(|(ra, a), (rb, b)| {
        ra.cmp(rb)
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.task.cmp(&b.task))
            .then_with(|| a.title.cmp(&b.title))
    });
    keyed.into_iter().map(|(_, h)| h).collect()
}

impl Index {
    /// The suggestion search's notes for `text` (R-3.2.24): what [`Index::search`] finds,
    /// ranked by title, without `from`, the note the link is being written in.
    #[must_use]
    pub fn suggest_notes(&self, text: &str, from: Option<&VaultPath>) -> Vec<SearchHit> {
        let found = self
            .search(text, SearchKind::Notes)
            .into_iter()
            .filter(|h| from.is_none_or(|f| h.path != *f))
            .collect();
        rank_notes(text, found)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests fail loudly by design

    use std::collections::BTreeMap;

    use proptest::prelude::*;

    use super::*;
    use crate::index::IndexConfig;

    fn vp(s: &str) -> VaultPath {
        VaultPath::new(s).unwrap()
    }

    fn hit(path: &str, title: &str) -> SearchHit {
        SearchHit {
            path: vp(path),
            task: None,
            title: title.into(),
        }
    }

    fn index(files: &[(&str, &str)]) -> Index {
        Index::build(
            IndexConfig::default(),
            files.iter().map(|(p, c)| (vp(p), (*c).to_owned())),
        )
    }

    /// Path order, to compare hits as sets.
    fn by_path(a: &SearchHit, b: &SearchHit) -> std::cmp::Ordering {
        a.path.cmp(&b.path).then_with(|| a.title.cmp(&b.title))
    }

    fn titles(hits: &[SearchHit]) -> Vec<&str> {
        hits.iter().map(|h| h.title.as_str()).collect()
    }

    /// The owner's case (2026-12-08): `[[Launch p` in "Launch announcement" listed that note
    /// itself first, above "Launch plan", in path order. Now the note being edited is left out
    /// and the title that starts with the typed words leads.
    #[test]
    fn r_3_2_24_the_note_being_edited_is_not_suggested_and_title_matches_lead() {
        let ix = index(&[
            (
                "A note.md",
                "# A note\n\nThe launch plan is in its own note.\n",
            ),
            (
                "Launch announcement.md",
                "# Launch announcement\n\nWe launch with a press release.\n",
            ),
            ("Launch plan.md", "# Launch plan\n\nSteps.\n"),
            ("Plans/Launch.md", "# Plans for the launch\n\nDraft.\n"),
        ]);
        let from = vp("Launch announcement.md");
        assert_eq!(
            titles(&ix.suggest_notes("Launch p", Some(&from))),
            ["Launch plan", "Plans for the launch", "A note"]
        );
        // Without a note being edited (a capture field) every match is offered, ranked.
        assert_eq!(
            titles(&ix.suggest_notes("Launch p", None)),
            [
                "Launch plan",
                "Plans for the launch",
                "A note",
                "Launch announcement"
            ]
        );
    }

    #[test]
    fn r_3_2_24_title_matches_come_before_body_matches_prefix_first_then_shorter() {
        let ix = index(&[
            ("a.md", "# Groceries\n\nBuy milk for the weekly review.\n"),
            ("b.md", "# The weekly review checklist\n\nx\n"),
            ("c.md", "# Weekly review\n\nx\n"),
            ("d.md", "# Weekly review notes\n\nx\n"),
            ("e.md", "# Review weekly\n\nx\n"),
            ("f.md", "# Weekly reviews\n\nx\n"),
        ]);
        assert_eq!(
            titles(&ix.suggest_notes("weekly rev", None)),
            [
                // Starts with the typed words: fewer words first, then fewer characters.
                "Weekly review",
                "Weekly reviews",
                "Weekly review notes",
                // Has every word, not at the start.
                "Review weekly",
                "The weekly review checklist",
                // The body only.
                "Groceries",
            ]
        );
    }

    #[test]
    fn r_3_2_24_equal_titles_keep_path_order() {
        let hits = vec![
            hit("z.md", "Plan"),
            hit("a.md", "Plan"),
            hit("m/b.md", "Plan"),
        ];
        let ranked = rank_notes("plan", hits);
        let paths: Vec<&str> = ranked.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(paths, ["a.md", "m/b.md", "z.md"]);
    }

    #[test]
    fn r_3_2_24_title_match_compares_words_folded() {
        let w = |s: &str| folded(s);
        assert_eq!(
            title_match(&w("CAFÉ n"), &w("Café notes")),
            TitleMatch::Starts
        );
        assert_eq!(title_match(&w("notes"), &w("Café notes")), TitleMatch::Has);
        assert_eq!(title_match(&w("tea"), &w("Café notes")), TitleMatch::Body);
        assert_eq!(title_match(&w(""), &w("Café notes")), TitleMatch::Body);
        // More typed words than the title has never starts it.
        assert_eq!(
            title_match(&w("café notes x"), &w("Café notes")),
            TitleMatch::Body
        );
    }

    const WORDS: &[&str] = &[
        "launch", "plan", "plans", "la", "Pl", "review", "Ünder", "x1",
    ];

    fn arb_title() -> impl Strategy<Value = String> {
        prop::collection::vec(prop::sample::select(WORDS.to_vec()), 1..4).prop_map(|w| w.join(" "))
    }

    fn arb_vault() -> impl Strategy<Value = Vec<(String, String, String)>> {
        prop::collection::btree_map(
            "[a-c]{1,2}(/[a-c]{1,2})?",
            (arb_title(), arb_title()),
            0..10,
        )
        .prop_map(|m| {
            m.into_iter()
                .map(|(p, (t, b))| (format!("{p}.md"), t, b))
                .collect()
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

        /// R-3.2.24: the ranking is a permutation of what the search matched, the note being
        /// edited alone left out, and the same whatever order the matches came in.
        #[test]
        fn ranking_is_a_deterministic_permutation_of_the_matches(
            vault in arb_vault(),
            query in arb_title(),
            from in prop::option::of(0usize..10),
            seed in any::<u64>(),
        ) {
            let files: Vec<(String, String)> = vault
                .iter()
                .map(|(p, t, b)| (p.clone(), format!("# {t}\n\n{b}\n")))
                .collect();
            let ix = Index::build(IndexConfig::default(), files.iter().map(|(p, c)| (vp(p), c.clone())));
            let from = from.and_then(|i| vault.get(i)).map(|(p, _, _)| vp(p));
            let ranked = ix.suggest_notes(&query, from.as_ref());
            let mut expected: Vec<SearchHit> = ix
                .search(&query, SearchKind::Notes)
                .into_iter()
                .filter(|h| Some(&h.path) != from.as_ref())
                .collect();
            let mut got = ranked.clone();
            got.sort_by(by_path);
            expected.sort_by(by_path);
            prop_assert_eq!(&got, &expected);
            // The same for the matches in any order.
            let mut shuffled = expected.clone();
            let mut state = seed | 1;
            for i in (1..shuffled.len()).rev() {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let j = usize::try_from(state % (i as u64 + 1)).unwrap();
                shuffled.swap(i, j);
            }
            prop_assert_eq!(&rank_notes(&query, shuffled), &ranked);
            // A title match never follows a body match.
            let wanted = folded(&query);
            let tiers: Vec<TitleMatch> = ranked.iter().map(|h| rank(&wanted, h).title).collect();
            prop_assert!(tiers.windows(2).all(|w| w[0] <= w[1]), "{:?}", tiers);
        }

        /// R-3.2.24 (2026-12-09: the headings are found through their own word table, not by
        /// splitting every heading on every key): the headings found are exactly those every
        /// typed word starts a word of, in path and line order, also after edits and removals.
        #[test]
        fn headings_are_found_as_splitting_each_heading_would_find_them(
            vault in prop::collection::btree_map(
                "[a-c]{1,2}(/[a-c]{1,2})?",
                prop::collection::vec(arb_title(), 0..4),
                0..8,
            ),
            edits in prop::collection::vec(("[a-c]{1,2}", prop::option::of(arb_title())), 0..4),
            query in prop_oneof![arb_title(), Just(String::new()), Just("l P".to_owned())],
        ) {
            let text = |headings: &[String]| {
                let mut t = String::from("# Note\n\n");
                for h in headings {
                    t.push_str("## ");
                    t.push_str(h);
                    t.push_str("\n\nText.\n\n");
                }
                t
            };
            let mut files: BTreeMap<String, String> = vault
                .iter()
                .map(|(p, hs)| (format!("{p}.md"), text(hs)))
                .collect();
            let mut ix = Index::build(IndexConfig::default(), files.iter().map(|(p, c)| (vp(p), c.clone())));
            for (p, heading) in edits {
                let p = format!("{p}.md");
                if let Some(h) = heading {
                    let t = text(&[h]);
                    ix.upsert(vp(&p), t.clone());
                    files.insert(p, t);
                } else {
                    ix.remove(&vp(&p));
                    files.remove(&p);
                }
            }
            let wanted = folded(&query);
            let mut expected = Vec::new();
            for (p, t) in &files {
                for (i, line) in t.lines().enumerate() {
                    let Some(h) = line.strip_prefix("# ").or_else(|| line.strip_prefix("## ")) else {
                        continue;
                    };
                    let have = folded(h);
                    if !wanted.is_empty() && wanted.iter().all(|w| have.iter().any(|x| x.starts_with(w.as_str()))) {
                        expected.push((p.clone(), u32::try_from(i + 1).unwrap(), h.to_owned()));
                    }
                }
            }
            let got: Vec<(String, u32, String)> = ix
                .search_headings(&query)
                .into_iter()
                .map(|h| (h.path.to_string(), h.line, h.text))
                .collect();
            prop_assert_eq!(got, expected);
        }
    }
}
