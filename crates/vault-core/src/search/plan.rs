// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a search's text asks for (R-3.2.29): its words and `"phrases"` for the full text, and
//! the query-language terms (`#tag`, `due:`, `is:`, 02-queries) that filter the hits.

use crate::query::{Expr, Query, Term as QueryTerm, parse_marking_bare};

use super::language::Stemmer;
use super::words::{char_len, words};

/// Words of at least this many letters also match at one edit (R-3.2.29).
pub(crate) const FUZZY_MIN_LETTERS: usize = 5;

/// One word of the full-text query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Term {
    /// The word, normalised.
    pub norm: String,
    /// Its stem in the index's language (the word itself without a stemmer).
    pub stem: String,
    /// The last word of the query: it also matches as a prefix (search as you type).
    pub prefix: bool,
    /// Long enough to match at one edit.
    pub fuzzy: bool,
}

/// One piece of the full-text query: a word, a `"phrase"`, or words joined by `or`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    Word(Term),
    /// Two words or more, in order.
    Phrase(Vec<Term>),
    /// Two branches or more joined by `or` (R-3.2.29): a document matches any of them, and
    /// scores by every one it matches. Each branch is pieces that must all match.
    Any(Vec<Vec<Piece>>),
}

/// A parsed search text.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Plan {
    /// The full text: pieces that must all match, in typed order.
    pub text: Vec<Piece>,
    /// The words and phrases as typed, a phrase in quotes, for "No hits for …".
    pub typed: Vec<String>,
    /// The query-language part, if any.
    pub filter: Option<Expr>,
}

/// Builds the full-text pieces of a plan.
struct Builder<'a> {
    stemmer: &'a mut Stemmer,
    simple: bool,
    typed: Vec<String>,
}

impl Builder<'_> {
    fn term(&mut self, norm: String) -> Term {
        Term {
            stem: if self.simple {
                norm.clone()
            } else {
                self.stemmer.stem(&norm)
            },
            prefix: self.simple,
            fuzzy: !self.simple && char_len(&norm) >= FUZZY_MIN_LETTERS,
            norm,
        }
    }

    /// The pieces of one text term: a phrase when it was quoted (`bare` false) and holds two
    /// words or more, else its words (a bare `follow-u` or `l'équi` is words, R-3.2.29).
    fn text(&mut self, piece: &str, bare: bool, out: &mut Vec<Piece>) {
        let ws = words(piece);
        if ws.is_empty() {
            return;
        }
        if !self.simple && !bare && ws.len() > 1 {
            self.typed.push(format!("\"{}\"", piece.trim()));
            let phrase = ws.into_iter().map(|w| self.term(w.norm)).collect();
            out.push(Piece::Phrase(phrase));
        } else {
            if self.simple && ws.len() > 1 {
                self.typed
                    .extend(ws.iter().map(|w| piece[w.span.range()].to_owned()));
            } else {
                self.typed.push(piece.trim().to_owned());
            }
            for w in ws {
                let t = self.term(w.norm);
                out.push(Piece::Word(t));
            }
        }
    }

    /// The pieces of a full-text expression ([`is_text`]), its text terms taking their bare
    /// flags in source order. A branch of an `or` without words is dropped; an `or` left with
    /// one branch is that branch.
    fn expr(&mut self, e: Expr, flags: &mut std::vec::IntoIter<bool>, out: &mut Vec<Piece>) {
        match e {
            Expr::Term(QueryTerm::Text(s)) => {
                let bare = flags.next().unwrap_or(false);
                self.text(&s, bare, out);
            }
            Expr::And(xs) => {
                for x in xs {
                    self.expr(x, flags, out);
                }
            }
            Expr::Or(xs) => {
                let mut branches: Vec<Vec<Piece>> = Vec::new();
                for x in xs {
                    let mut branch = Vec::new();
                    self.expr(x, flags, &mut branch);
                    if !branch.is_empty() {
                        branches.push(branch);
                    }
                }
                match branches.len() {
                    0 => {}
                    1 => out.extend(branches.pop().unwrap_or_default()),
                    _ => out.push(Piece::Any(branches)),
                }
            }
            // Not reached: [`is_text`] holds only text, `and` and `or`.
            Expr::Not(_) | Expr::Term(_) => {}
        }
    }
}

/// Whether `expr` is words only, joined by `and` or `or`: ranked search reads it as full text
/// (R-3.2.29). An `or` with any query-language term or a negation in it filters as in a view.
fn is_text(expr: &Expr) -> bool {
    match expr {
        Expr::Term(QueryTerm::Text(_)) => true,
        Expr::And(xs) | Expr::Or(xs) => xs.iter().all(is_text),
        Expr::Not(_) | Expr::Term(_) => false,
    }
}

/// The last word or phrase of `pieces` in typed order.
fn last_mut(pieces: &mut [Piece]) -> Option<&mut Piece> {
    match pieces.last_mut()? {
        Piece::Any(branches) => last_mut(branches.last_mut()?),
        leaf => Some(leaf),
    }
}

impl Plan {
    /// Reads `text`. When it is a query (02) without `sort:` or `group:`, its words and phrases
    /// (joined by `and` or `or`, R-3.2.29) are the full text and every other term is the
    /// filter; an `or` that holds a query-language term filters whole, as in a view. Text that
    /// does not parse as a query (a term half typed, `due:`) is all full text, word by word, so
    /// typing never fails.
    /// `simple`: the web build's matching (R-3.2.24), every word a prefix, no phrases, no stems.
    pub(crate) fn new(text: &str, stemmer: &mut Stemmer, simple: bool) -> Self {
        let mut b = Builder {
            stemmer,
            simple,
            typed: Vec::new(),
        };
        let mut pieces: Vec<Piece> = Vec::new();
        let mut filter: Vec<Expr> = Vec::new();
        match parse_marking_bare(text) {
            Ok((
                Query {
                    filter: f,
                    sort,
                    group: None,
                },
                bare,
            )) if sort.is_empty() => {
                let items = match f {
                    None => Vec::new(),
                    Some(Expr::And(xs)) => xs,
                    Some(x) => vec![x],
                };
                // `bare` follows the text terms in source order, which is the items' pre-order.
                let mut flags = bare.into_iter();
                for item in items {
                    if is_text(&item) {
                        b.expr(item, &mut flags, &mut pieces);
                    } else {
                        flags.by_ref().take(text_terms(&item)).for_each(drop);
                        filter.push(item);
                    }
                }
            }
            _ => {
                for w in text.split_whitespace() {
                    b.text(w, true, &mut pieces);
                }
            }
        }
        // The last word typed matches as a prefix too, unless the text ends in a phrase.
        if let Some(Piece::Word(t)) = last_mut(&mut pieces) {
            t.prefix = true;
        }
        Self {
            text: pieces,
            typed: b.typed,
            filter: match filter.len() {
                0 => None,
                1 => filter.pop(),
                _ => Some(Expr::And(filter)),
            },
        }
    }

    /// Whether there is no full text to search.
    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Every word and every phrase of the full text, wherever it stands, in typed order, for
    /// the plan's tests.
    #[cfg(test)]
    pub(crate) fn leaves(&self) -> (Vec<&Term>, Vec<&[Term]>) {
        fn walk<'a>(pieces: &'a [Piece], ws: &mut Vec<&'a Term>, ps: &mut Vec<&'a [Term]>) {
            for p in pieces {
                match p {
                    Piece::Word(t) => ws.push(t),
                    Piece::Phrase(ts) => ps.push(ts),
                    Piece::Any(branches) => {
                        for b in branches {
                            walk(b, ws, ps);
                        }
                    }
                }
            }
        }
        let (mut ws, mut ps) = (Vec::new(), Vec::new());
        walk(&self.text, &mut ws, &mut ps);
        (ws, ps)
    }

    /// The filter's canonical text.
    pub(crate) fn filter_text(&self) -> Option<String> {
        self.filter.as_ref().map(|f| {
            Query {
                filter: Some(f.clone()),
                sort: vec![],
                group: None,
            }
            .to_string()
        })
    }
}

/// How many text terms `expr` holds, so the bare flags stay aligned with the terms.
fn text_terms(expr: &Expr) -> usize {
    match expr {
        Expr::Term(QueryTerm::Text(_)) => 1,
        Expr::Term(_) => 0,
        Expr::Not(x) => text_terms(x),
        Expr::And(xs) | Expr::Or(xs) => xs.iter().map(text_terms).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::language::Lang;
    use super::*;

    fn plan(text: &str) -> Plan {
        Plan::new(text, &mut Stemmer::new(Some(Lang::English)), false)
    }

    /// Every word of the full text, wherever it stands.
    fn terms(p: &Plan) -> Vec<Term> {
        p.leaves().0.into_iter().cloned().collect()
    }

    /// Every phrase of the full text.
    fn phrases(p: &Plan) -> Vec<Vec<Term>> {
        p.leaves().1.into_iter().map(<[Term]>::to_vec).collect()
    }

    #[test]
    fn words_phrases_and_filter_terms_are_told_apart() {
        // R-3.2.29: words and "phrases" are the full text; query-language terms filter.
        let p = plan("invoice \"next steps\" #work due:this-week plann");
        let (ts, ps) = (terms(&p), phrases(&p));
        let norms: Vec<&str> = ts.iter().map(|t| t.norm.as_str()).collect();
        assert_eq!(norms, ["invoice", "plann"]);
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0][1].stem, "step");
        assert_eq!(p.typed, ["invoice", "\"next steps\"", "plann"]);
        assert_eq!(p.filter_text().as_deref(), Some("#work due:this-week"));
        // The last word is a prefix; words of 5 letters or more are fuzzy.
        assert!(!ts[0].prefix && ts[1].prefix);
        assert!(ts[0].fuzzy && ts[1].fuzzy);
        assert!(!terms(&plan("plan"))[0].fuzzy);
    }

    #[test]
    fn text_that_is_no_query_is_all_full_text() {
        let p = plan("invoice due:");
        assert_eq!(terms(&p).len(), 2);
        assert!(p.filter.is_none());
        let p = plan("tasks\nsort: due");
        assert_eq!(terms(&p).len(), 3);
        assert!(plan("").is_empty() && plan(" — ").is_empty());
        // A phrase last: no prefix.
        assert!(terms(&plan("a \"b c\"")).iter().all(|t| !t.prefix));
    }

    #[test]
    fn a_bare_word_with_a_hyphen_or_apostrophe_is_words_the_last_a_prefix() {
        // R-3.2.29: only `"…"` is a phrase; a half-typed `follow-u` still searches as you type.
        for text in ["follow-u", "e-ma", "plan follow-u"] {
            let p = plan(text);
            let ts = terms(&p);
            assert!(phrases(&p).is_empty(), "{text}");
            assert!(ts.last().is_some_and(|t| t.prefix), "{text}");
            assert!(ts.iter().rev().skip(1).all(|t| !t.prefix), "{text}");
            assert_eq!(
                p.typed.last().map(String::as_str),
                text.split(' ').next_back()
            );
        }
        let fr = Plan::new("l'équi", &mut Stemmer::new(Some(Lang::French)), false);
        let fts = terms(&fr);
        let norms: Vec<&str> = fts.iter().map(|t| t.norm.as_str()).collect();
        assert_eq!(norms, ["l", "équi"]);
        assert!(phrases(&fr).is_empty() && fts[1].prefix);
        assert_eq!(fr.typed, ["l'équi"]);
        // Quoted, the same text is a phrase, and a phrase last gives no prefix.
        let q = plan("\"follow-up\"");
        assert_eq!(phrases(&q).len(), 1);
        assert_eq!(terms(&q), []);
        assert_eq!(q.typed, ["\"follow-up\""]);
        // A quoted phrase inside a filter does not shift which top-level words are bare.
        let q = plan("(\"a b\" or #x) follow-u");
        assert!(phrases(&q).is_empty() && terms(&q).last().is_some_and(|t| t.prefix));
        let q = plan("(c or #x) \"follow-up\"");
        assert_eq!(phrases(&q).len(), 1);
    }

    #[test]
    fn the_simple_plan_has_prefixes_only() {
        // The web build (R-3.2.29): every word as R-3.2.24 matches it.
        let p = Plan::new("\"Next steps\" plan", &mut Stemmer::new(None), true);
        assert_eq!(phrases(&p).len(), 0);
        assert_eq!(p.typed, ["Next", "steps", "plan"]);
        assert!(
            terms(&p)
                .iter()
                .all(|t| t.prefix && !t.fuzzy && t.stem == t.norm)
        );
    }

    #[test]
    fn words_joined_by_or_are_a_ranked_or_of_full_text() {
        // R-3.2.29 (decision 2026-11-28-or-in-search-is-a-ranked-or-of-words): words under
        // `or`, in parentheses with it too, are full text; the last word is still a prefix.
        let p = plan("invoice or r");
        assert!(p.filter.is_none());
        assert_eq!(p.typed, ["invoice", "r"]);
        let Some(Piece::Any(branches)) = p.text.first() else {
            panic!("{p:?}")
        };
        assert_eq!(branches.len(), 2);
        assert!(matches!(&branches[1][..], [Piece::Word(t)] if t.norm == "r" && t.prefix));
        assert!(matches!(&branches[0][..], [Piece::Word(t)] if !t.prefix && t.fuzzy));
        // In parentheses beside a filter term, with an `and` inside a branch and a phrase.
        let p = plan("(invoice or \"bank receipt\" or paid bill) #work");
        assert_eq!(p.filter_text().as_deref(), Some("#work"));
        assert_eq!(p.text.len(), 1);
        assert_eq!(phrases(&p).len(), 1);
        let norms: Vec<String> = terms(&p).into_iter().map(|t| t.norm).collect();
        assert_eq!(norms, ["invoice", "paid", "bill"]);
        assert!(terms(&p).last().is_some_and(|t| t.prefix));
        // A branch without words drops out; an `or` left with one branch is that branch.
        let p = plan("invoice or —");
        assert!(matches!(&p.text[..], [Piece::Word(t)] if t.norm == "invoice"));
        // Query-language terms joined by `or` filter as in a view; so does an `or` that mixes
        // words with them or with a negation (assumed 2026-11-28, not confirmed).
        for text in [
            "#work or #home",
            "(invoice or #work)",
            "invoice or -receipt",
        ] {
            let p = plan(text);
            assert!(p.is_empty(), "{text}");
            assert!(p.filter.is_some(), "{text}");
        }
        let p = plan("(invoice or #work) plan");
        assert_eq!(p.typed, ["plan"]);
        assert!(terms(&p)[0].prefix);
    }
}
