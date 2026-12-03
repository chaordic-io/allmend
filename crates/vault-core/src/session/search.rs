// SPDX-License-Identifier: AGPL-3.0-or-later
//! Ranked search (R-3.2.29, R-3.10.5): the full text through the device's search index, the
//! query-language terms through the query engine, and the hits with their snippets. The index
//! follows every change the session takes in (`Session::search_changed`).

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::format::ParsedNote;
use crate::index::NoteTasks;
use crate::paths::VaultPath;
use crate::query::eval::{eq_ci, path_has_prefix, tag_matches};
use crate::query::{Expr, ProjectSpec, Query, ResolvedDate, ResolvedQuery, Term};
use crate::search::language::{Lang, Stemmer, lang_name};
#[cfg(any(test, target_arch = "wasm32"))]
use crate::search::plan::Piece;
use crate::search::plan::Plan;
use crate::search::snippet::{cut, highlights};
use crate::search::{Doc, NoteText, Storage, searchable};

use super::api::{
    HitKind, RankedHit, SearchIndexStatus, SearchRequest, SearchResult, SearchScope, StatusChoice,
};
use super::lists::{conjoin, conjuncts, status_fixed, with_status};
use super::{ApiError, Session};

/// The hits a request gets without a limit (R-3.3.76).
pub const DEFAULT_LIMIT: usize = 20;

/// The locale a session searches in when a request names none and the client set none.
pub const DEFAULT_LOCALE: &str = "en-US";

/// The session's search index and the language it was made for.
#[derive(Default)]
pub(crate) struct SearchState {
    /// The locale requests without one use ([`Session::with_search_locale`]).
    pub locale: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    engine: Option<crate::search::engine::Engine>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SearchState {
    pub(super) fn engine_mut(&mut self) -> Option<&mut crate::search::engine::Engine> {
        self.engine.as_mut()
    }

    pub(super) fn engine_ref(&self) -> Option<&crate::search::engine::Engine> {
        self.engine.as_ref()
    }
}

/// A note as the filter reads it.
struct NoteCtx<'a> {
    session: &'a Session,
    note: &'a ParsedNote,
}

impl NoteCtx<'_> {
    /// Whether the note matches a filter term; terms only tasks have (status, dates, priority,
    /// assignees, tokens) never match a note (R-3.2.29).
    fn term(&self, t: &Term<ResolvedDate>) -> bool {
        let path = &self.note.path;
        let index = &self.session.index;
        match t {
            Term::Text(s) => {
                let needle = s.to_lowercase();
                self.note.title.to_lowercase().contains(&needle)
                    || self.note.source().to_lowercase().contains(&needle)
            }
            // Not through `Index::note`, whose copy of the note's summary cost every
            // candidate of a `#tag` search an allocation or more (R-3.2.29).
            Term::Tag(q) => index
                .note_tags(path)
                .is_some_and(|mut tags| tags.any(|t| tag_matches(t, q))),
            Term::In(prefix) => path_has_prefix(path.as_str(), prefix),
            Term::Note(title) => eq_ci(&self.note.title, title),
            Term::Project(ProjectSpec::None) => index.note_projects(path).is_empty(),
            Term::Project(ProjectSpec::Named(n)) => index
                .note_projects(path)
                .iter()
                .any(|(key, title)| eq_ci(key, n) || eq_ci(title, n)),
            Term::Links(target) => index.note_link_names(path).iter().any(|l| eq_ci(l, target)),
            Term::Vault(v) => eq_ci(&self.session.vault.config().name, v),
            Term::Status(_)
            | Term::Blocked
            | Term::StatusName(_)
            | Term::Date { .. }
            | Term::Priority { .. }
            | Term::Assign(_)
            | Term::Procedure(_)
            | Term::Has(_)
            | Term::Field { .. } => false,
        }
    }

    fn matches(&self, e: &Expr<ResolvedDate>) -> bool {
        match e {
            Expr::Term(t) => self.term(t),
            Expr::Not(x) => !self.matches(x),
            Expr::And(xs) => xs.iter().all(|x| self.matches(x)),
            Expr::Or(xs) => xs.iter().any(|x| self.matches(x)),
        }
    }
}

/// The filters a request makes: one for notes (its terms, folder and project) and one for tasks
/// (the same, with the status choice).
struct Filters {
    notes: Option<Expr<ResolvedDate>>,
    tasks: ResolvedQuery,
    any: bool,
}

impl Session {
    /// The locale requests without one search in (the CLI: the system's); the default is
    /// [`DEFAULT_LOCALE`].
    #[must_use]
    pub fn with_search_locale(self, locale: &str) -> Self {
        if let Ok(mut st) = self.search.lock() {
            st.locale = Some(locale.to_owned());
        }
        self
    }

    /// Ranked search (R-3.2.29): the request's words and phrases as full text, ranked by BM25
    /// with the field boosts (ties in path order), filtered by its query-language terms, folder,
    /// project and status, cut to its limit.
    ///
    /// # Errors
    /// `io` when the search index fails.
    pub fn search(&self, request: &SearchRequest) -> Result<SearchResult, ApiError> {
        let lang = self.search_lang(request.locale.as_deref());
        let mut stemmer = Stemmer::new(lang);
        let simple = cfg!(target_arch = "wasm32");
        let plan = Plan::new(&request.text, &mut stemmer, simple);
        let filters = self.filters(&plan, request);
        let mut result = SearchResult {
            words: plan.typed.clone(),
            filter: plan.filter_text(),
            ..SearchResult::default()
        };
        if plan.is_empty() && !filters.any {
            return Ok(result);
        }
        // One entry per PDF (R-3.2.48), so a file's many pages cost one entry in the sort and
        // the filters.
        let mut found = self.candidates(&plan, request.titles, lang)?;
        let now = self.now_zoned();
        // Filtered before the sort, which then orders only what passes: a word at one edit from
        // every task's (`invoice3` beside `invoice1`) or a filter alone makes every document a
        // candidate (R-3.2.29). Each note's tasks are looked up once, not once per task.
        let mut tasks: HashMap<VaultPath, Option<NoteTasks<'_>>> = HashMap::new();
        found.retain(|(_, d, _)| {
            let kind = match request.kind {
                SearchScope::All => true,
                SearchScope::Notes => d.task.is_none() && d.page.is_none(),
                SearchScope::Tasks => d.task.is_some(),
                SearchScope::Files => d.page.is_some(),
            };
            kind && self.passes(d, &filters, &now, &mut tasks)
        });
        found.sort_by(|(a, x, _), (b, y, _)| {
            b.partial_cmp(a).unwrap_or(Ordering::Equal).then(x.cmp(y))
        });
        result.total = found.len();
        let limit = request.limit.unwrap_or(DEFAULT_LIMIT);
        result.hits = found
            .into_iter()
            .take(limit)
            .filter_map(|(score, d, more)| {
                let mut hit = self.hit(score, &d, &plan, &mut stemmer, &now)?;
                hit.more_pages = more;
                Some(hit)
            })
            .collect();
        Ok(result)
    }

    /// The search index's state (R-3.3.76), brought up to date first.
    ///
    /// # Errors
    /// `io` when the search index fails.
    pub fn search_index_status(&self, locale: Option<&str>) -> Result<SearchIndexStatus, ApiError> {
        let lang = self.search_lang(locale);
        let mut st = self.search_state()?;
        self.ensure_engine(&mut st, lang)?;
        Ok(self.status_of(&st, lang))
    }

    /// Throws the search index away and builds it again from the notes (R-3.3.76).
    ///
    /// # Errors
    /// `io` when the search index fails.
    pub fn rebuild_search_index(
        &self,
        locale: Option<&str>,
    ) -> Result<SearchIndexStatus, ApiError> {
        let lang = self.search_lang(locale);
        let mut st = self.search_state()?;
        self.open_engine(&mut st, lang, true)?;
        Ok(self.status_of(&st, lang))
    }

    pub(super) fn search_state(&self) -> Result<std::sync::MutexGuard<'_, SearchState>, ApiError> {
        self.search
            .lock()
            .map_err(|_| ApiError::io("the search index is unusable after a failure"))
    }

    pub(super) fn search_lang(&self, locale: Option<&str>) -> Option<Lang> {
        let session = self.search.lock().ok().and_then(|st| st.locale.clone());
        Lang::for_locale(locale.or(session.as_deref()).unwrap_or(DEFAULT_LOCALE))
    }

    fn status_of(&self, st: &SearchState, lang: Option<Lang>) -> SearchIndexStatus {
        #[cfg(not(target_arch = "wasm32"))]
        let (storage, (notes, tasks), bytes, updated) =
            st.engine
                .as_ref()
                .map_or((Storage::Memory, (0, 0), 0, None), |e| {
                    (
                        e.storage(),
                        e.counts(),
                        e.bytes(),
                        e.updated().map(str::to_owned),
                    )
                });
        #[cfg(target_arch = "wasm32")]
        let (storage, (notes, tasks), bytes, updated) = {
            let notes = self.notes.keys().filter(|p| searchable(p)).count();
            let tasks = self
                .notes
                .values()
                .filter(|n| searchable(&n.path) && !self.index.tasks_hidden(&n.path))
                .map(|n| n.tasks.len())
                .sum();
            let _ = st;
            (Storage::Memory, (notes, tasks), 0, None)
        };
        #[cfg(not(target_arch = "wasm32"))]
        let (pdfs, scanning) = {
            let engine = st.engine.as_ref();
            let indexed = |p: &crate::paths::VaultPath| {
                engine.and_then(|e| e.file_hash(p)).map(str::to_owned)
            };
            let (mut pdfs, scanning) = self.pdf_status(&indexed);
            pdfs.pages = engine.map_or(0, |e| e.file_counts().1);
            (pdfs, scanning)
        };
        #[cfg(target_arch = "wasm32")]
        let (mut pdfs, scanning) = self.pdf_status(&|_| None);
        #[cfg(target_arch = "wasm32")]
        {
            pdfs.pages = self.pdf_page_count();
        }
        SearchIndexStatus {
            vault: self.id.clone(),
            storage: storage.name().to_owned(),
            language: lang_name(lang).to_owned(),
            notes,
            tasks,
            bytes,
            updated,
            pdfs,
            scanning,
        }
    }

    /// A note's fields for the index.
    fn note_text<'a>(&'a self, note: &'a ParsedNote) -> NoteText<'a> {
        let tags = self
            .index
            .note_tags(&note.path)
            .map_or_default(Iterator::collect);
        let template = self.index.is_template(&note.path);
        let mut hash = self
            .index
            .hash(&note.path)
            .map_or_else(String::new, crate::vault::ContentHash::to_hex);
        // Whether it is a template is part of the version indexed: a note that becomes one, or
        // stops being one, when the `templates` setting changes is taken in again, though its
        // text is the same (R-3.1.75).
        if template {
            hash.push_str("+template");
        }
        let mut text = NoteText::new(note, hash, tags);
        // A template's or a procedure's tasks are no tasks (R-3.1.75, R-3.1.77): the note is
        // found, its tasks are not. A procedure is one by its own text, so its hash says so.
        if template || self.index.tasks_hidden(&note.path) {
            text.tasks.clear();
        }
        text
    }

    /// Brings the index up to date for notes the session re-read (or dropped).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn search_changed(&self, paths: &[crate::paths::VaultPath]) {
        {
            let Ok(mut st) = self.search.lock() else {
                return;
            };
            let Some(engine) = st.engine.as_mut() else {
                return;
            };
            for path in paths.iter().filter(|p| p.is_markdown()) {
                match self.notes.get(path).filter(|n| searchable(&n.path)) {
                    // A failed update leaves the note's last version; the next search's
                    // reconciliation by hash takes it in.
                    Some(note) => drop(engine.upsert(&self.note_text(note))),
                    None => engine.remove(path),
                }
            }
        }
    }

    /// Opens the index for `lang` when there is none or it is of another language, and brings
    /// it up to date with every note: on disk it may lag behind files changed while no session
    /// had it open.
    pub(super) fn ensure_engine(
        &self,
        st: &mut SearchState,
        lang: Option<Lang>,
    ) -> Result<(), ApiError> {
        self.open_engine(st, lang, false)
    }

    /// Opens the index for `lang` unless it is open, or, with `anew`, always and emptied first
    /// (`index rebuild`, R-3.3.76: a fresh session has none open, and a disk index that reads
    /// back fine may still hold what an earlier build wrote); then catches it up and commits.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_engine(
        &self,
        st: &mut SearchState,
        lang: Option<Lang>,
        anew: bool,
    ) -> Result<(), ApiError> {
        use crate::search::engine::Engine;
        let io = |e: tantivy::TantivyError| ApiError::io(format!("search index: {e}"));
        if anew || st.engine.as_ref().is_none_or(|e| e.lang() != lang) {
            // Dropped first, so its writer's lock is free for the one opened next.
            st.engine = None;
            let local = self.vault.fs().local_dir();
            let mut engine = Engine::open(local.as_deref(), lang).map_err(io)?;
            if anew {
                engine.clear().map_err(io)?;
            }
            let stale: Vec<crate::paths::VaultPath> = engine
                .paths()
                .filter(|p| !self.notes.get(*p).is_some_and(|n| searchable(&n.path)))
                .cloned()
                .collect();
            for p in &stale {
                engine.remove(p);
            }
            for note in self.notes.values().filter(|n| searchable(&n.path)) {
                engine.upsert(&self.note_text(note)).map_err(io)?;
            }
            // The PDFs' pages from the cache (R-3.2.48): a rebuild reads no PDF again.
            self.pdf_reindex(&mut engine).map_err(io)?;
            st.engine = Some(engine);
        }
        if let Some(engine) = st.engine.as_mut() {
            engine.commit(self.vault.clock().now()).map_err(io)?;
        }
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    #[allow(clippy::unnecessary_wraps, clippy::unused_self)] // the native build's signature
    fn open_engine(
        &self,
        _st: &mut SearchState,
        _lang: Option<Lang>,
        _anew: bool,
    ) -> Result<(), ApiError> {
        Ok(())
    }

    /// Every document the plan matches, with its score.
    #[cfg(not(target_arch = "wasm32"))]
    fn candidates(
        &self,
        plan: &Plan,
        titles: bool,
        lang: Option<Lang>,
    ) -> Result<Vec<(f32, Doc, Vec<u32>)>, ApiError> {
        let mut st = self.search_state()?;
        self.ensure_engine(&mut st, lang)?;
        let Some(engine) = st.engine.as_ref() else {
            return Ok(Vec::new());
        };
        engine
            .search(plan, titles)
            .map_err(|e| ApiError::io(format!("search index: {e}")))
    }

    #[cfg(target_arch = "wasm32")]
    #[allow(clippy::unnecessary_wraps)] // the native build's signature
    fn candidates(
        &self,
        plan: &Plan,
        titles: bool,
        _lang: Option<Lang>,
    ) -> Result<Vec<(f32, Doc, Vec<u32>)>, ApiError> {
        Ok(one_per_file(self.simple_candidates(plan, titles)))
    }

    /// The web build's candidates (R-3.2.29): the suggestion search's matching (R-3.2.24),
    /// every word a prefix of a word of the note or task, any branch of words joined by `or`,
    /// all scored 0, so they stay in path order; with `titles`, of the note's title or path.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn simple_candidates(&self, plan: &Plan, titles: bool) -> Vec<(f32, Doc)> {
        let mut docs = self.simple_matching(&plan.text, titles);
        if !titles {
            // PDF pages join the matching (R-3.2.48): every word a prefix of a word on the page.
            docs.extend(self.simple_page_matching(&plan.text));
        }
        docs.into_iter().map(|d| (0.0, d)).collect()
    }

    /// The PDF pages holding every piece of `pieces` as the web build matches them, in path
    /// and page order; none for pieces without words.
    #[cfg(any(test, target_arch = "wasm32"))]
    fn simple_page_matching(&self, pieces: &[Piece]) -> Vec<Doc> {
        fn page_has(have: &[crate::search::words::Word], piece: &Piece) -> bool {
            match piece {
                Piece::Word(t) => have.iter().any(|h| h.norm.starts_with(t.norm.as_str())),
                Piece::Phrase(ts) => ts
                    .iter()
                    .all(|t| have.iter().any(|h| h.norm.starts_with(t.norm.as_str()))),
                Piece::Any(branches) => {
                    branches.iter().any(|b| b.iter().all(|p| page_has(have, p)))
                }
            }
        }
        if pieces.is_empty() {
            return Vec::new();
        }
        self.pdf_pages_matching(&|path, have| {
            searchable(path) && pieces.iter().all(|piece| page_has(have, piece))
        })
        .into_iter()
        .map(|(path, page)| Doc {
            path,
            task: None,
            page: Some(page),
        })
        .collect()
    }

    /// The documents holding every piece of `pieces` as [`Self::simple_candidates`] matches
    /// them: its words through the suggestion search, each `or` as the union of its branches.
    #[cfg(any(test, target_arch = "wasm32"))]
    fn simple_matching(&self, pieces: &[Piece], titles: bool) -> Vec<Doc> {
        let words: Vec<&str> = pieces
            .iter()
            .flat_map(|p| match p {
                Piece::Word(t) => std::slice::from_ref(t),
                Piece::Phrase(ts) => ts.as_slice(),
                Piece::Any(_) => &[],
            })
            .map(|t| t.norm.as_str())
            .collect();
        // Unrestricted until a piece narrows it: the whole vault is listed only for a text
        // with neither words nor an `or` (the empty query).
        let mut docs: Option<Vec<Doc>> = (!words.is_empty()).then(|| {
            self.index
                .search(&words.join(" "), crate::index::SearchKind::All)
                .into_iter()
                .filter(|h| searchable(&h.path))
                .filter(|h| {
                    !titles
                        || (h.task.is_none() && {
                            let have =
                                crate::search::words::words(&format!("{} {}", h.title, h.path));
                            words
                                .iter()
                                .all(|w| have.iter().any(|h| h.norm.starts_with(w)))
                        })
                })
                .map(|h| Doc {
                    path: h.path,
                    task: h.task,
                    page: None,
                })
                .collect()
        });
        for p in pieces {
            if let Piece::Any(branches) = p {
                let any: std::collections::BTreeSet<Doc> = branches
                    .iter()
                    .flat_map(|b| self.simple_matching(b, titles))
                    .collect();
                docs = Some(match docs {
                    Some(mut d) => {
                        d.retain(|d| any.contains(d));
                        d
                    }
                    // In path order, as the whole vault is listed.
                    None => any.into_iter().collect(),
                });
            }
        }
        docs.unwrap_or_else(|| {
            self.notes
                .values()
                .filter(|n| searchable(&n.path))
                .flat_map(|n| {
                    let tasks = if titles { 0 } else { n.tasks.len() };
                    std::iter::once(None)
                        .chain((0..tasks).map(Some))
                        .map(|task| Doc {
                            path: n.path.clone(),
                            task,
                            page: None,
                        })
                })
                .collect()
        })
    }

    fn filters(&self, plan: &Plan, request: &SearchRequest) -> Filters {
        let mut items = conjuncts(plan.filter.clone());
        if let Some(folder) = request.folder.as_deref().filter(|f| !f.is_empty()) {
            items.push(Expr::Term(Term::In(folder.to_owned())));
        }
        if let Some(key) = request.project.as_deref().filter(|k| !k.is_empty()) {
            items.push(Expr::Term(Term::Project(ProjectSpec::Named(
                key.to_owned(),
            ))));
        }
        let any = !items.is_empty();
        let user = Query {
            filter: conjoin(items),
            sort: vec![],
            group: None,
        };
        let today = self.today();
        let tasks = if status_fixed(&user) {
            user.clone()
        } else {
            with_status(
                user.clone(),
                request.status.unwrap_or(StatusChoice::All),
                false,
                today,
            )
        };
        Filters {
            notes: self.resolve(&user).filter,
            tasks: self.resolve(&tasks),
            any,
        }
    }

    /// Whether a candidate passes the request's filters; `tasks` holds the notes whose tasks
    /// were looked up already.
    fn passes<'a>(
        &'a self,
        d: &Doc,
        f: &Filters,
        now: &jiff::ZonedDateTime,
        tasks: &mut HashMap<VaultPath, Option<NoteTasks<'a>>>,
    ) -> bool {
        if d.page.is_some() {
            return self.files.contains(&d.path)
                && f.notes
                    .as_ref()
                    .is_none_or(|e| self.file_matches(&d.path, e));
        }
        match d.task {
            None => self.notes.get(&d.path).is_some_and(|note| {
                f.notes.as_ref().is_none_or(|e| {
                    NoteCtx {
                        session: self,
                        note,
                    }
                    .matches(e)
                })
            }),
            Some(i) => {
                let note = match tasks.get(&d.path) {
                    Some(n) => *n,
                    None => *tasks
                        .entry(d.path.clone())
                        .or_insert_with(|| self.index.note_tasks(&d.path)),
                };
                note.and_then(|n| n.task(i))
                    .is_some_and(|t| f.tasks.matches(&t.in_zone(now.time_zone()), ""))
            }
        }
    }

    fn hit(
        &self,
        score: f32,
        d: &Doc,
        plan: &Plan,
        stemmer: &mut Stemmer,
        now: &jiff::ZonedDateTime,
    ) -> Option<RankedHit> {
        if let Some(page) = d.page {
            let text = self.pdf_page_text(&d.path, page)?;
            let others = [d.path.as_str()];
            let (snippet, spans) = cut(&text, &highlights(&text, &others, plan, stemmer));
            return Some(RankedHit {
                kind: HitKind::File,
                vault: self.id.clone(),
                path: d.path.clone(),
                line: 0,
                title: d.path.file_name().to_owned(),
                snippet,
                highlights: spans,
                score,
                task: None,
                page: Some(page),
                more_pages: Vec::new(),
            });
        }
        let note = self.notes.get(&d.path)?;
        let text = self.note_text(note);
        let (kind, title, line, snippet, highlights, task) = match d.task {
            None => {
                // R-3.2.29: the note's other fields the index matched it by.
                let mut others = vec![text.title, text.path.as_str()];
                others.extend(&text.tags);
                let marks = highlights(text.body, &others, plan, stemmer);
                let line = marks.first().map_or(1, |m| {
                    let before = text.body[..m.start].matches('\n').count();
                    text.body_line + u32::try_from(before).unwrap_or(u32::MAX)
                });
                let (snippet, spans) = cut(text.body, &marks);
                (
                    HitKind::Note,
                    note.title.clone(),
                    line,
                    snippet,
                    spans,
                    None,
                )
            }
            Some(i) => {
                let t = self.index.task(&d.path, i)?;
                let task = text.tasks.get(i)?;
                let body = format!("{}\n{}", task.title, task.description);
                // Only the fields a task document is indexed by: its tags (not the note's path,
                // which only note documents carry), so a branch held through the path is no match.
                let others: Vec<&str> = task.tags.clone();
                let (snippet, spans) = cut(&body, &highlights(&body, &others, plan, stemmer));
                let row = self.row_at(&t, now);
                (
                    HitKind::Task,
                    row.title.clone(),
                    row.line,
                    snippet,
                    spans,
                    Some(row),
                )
            }
        };
        Some(RankedHit {
            kind,
            vault: self.id.clone(),
            path: d.path.clone(),
            line,
            title,
            snippet,
            highlights,
            score,
            task,
            page: None,
            more_pages: Vec::new(),
        })
    }

    /// Whether a PDF matches the notes' filter (R-3.2.48): `in:` by its folder, `project:` by
    /// its folder's project (R-3.2.21); every other term is one a PDF has nothing for (it has
    /// no title, tags, links or tasks), so it never matches.
    fn file_matches(&self, path: &crate::paths::VaultPath, e: &Expr<ResolvedDate>) -> bool {
        match e {
            Expr::Term(Term::In(prefix)) => path_has_prefix(path.as_str(), prefix),
            Expr::Term(Term::Project(ProjectSpec::None)) => {
                self.index.note_projects(path).is_empty()
            }
            Expr::Term(Term::Project(ProjectSpec::Named(n))) => self
                .index
                .note_projects(path)
                .iter()
                .any(|(key, title)| eq_ci(key, n) || eq_ci(title, n)),
            Expr::Term(Term::Vault(v)) => eq_ci(&self.vault.config().name, v),
            Expr::Term(_) => false,
            Expr::Not(x) => !self.file_matches(path, x),
            Expr::And(xs) => xs.iter().all(|x| self.file_matches(path, x)),
            Expr::Or(xs) => xs.iter().any(|x| self.file_matches(path, x)),
        }
    }
}

/// One hit per PDF for the web build's candidates ([`crate::search::by_file`], the rule the
/// index's search uses too); notes and tasks pass as they are.
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn one_per_file(found: Vec<(f32, Doc)>) -> Vec<(f32, Doc, Vec<u32>)> {
    let mut out: Vec<(f32, Doc, Vec<u32>)> = Vec::with_capacity(found.len());
    let mut pages = Vec::new();
    for (score, d) in found {
        match d.page {
            Some(page) => pages.push((score, d.path, page)),
            None => out.push((score, d, Vec::new())),
        }
    }
    for (score, path, best, more) in crate::search::by_file(pages) {
        out.push((
            score,
            Doc {
                path,
                task: None,
                page: Some(best),
            },
            more,
        ));
    }
    out
}

#[cfg(test)]
mod one_per_file_tests {
    use super::{Doc, one_per_file};
    use crate::paths::VaultPath;

    fn d(path: &str, page: Option<u32>) -> Doc {
        Doc {
            path: VaultPath::new(path).unwrap_or_else(|e| panic!("{e}")),
            task: None,
            page,
        }
    }

    #[test]
    fn r_3_2_48_the_web_build_groups_a_file_s_pages_under_its_best() {
        let grouped = one_per_file(vec![
            (0.0, d("a.md", None)),
            (0.0, d("m.pdf", Some(3))),
            (0.0, d("m.pdf", Some(1))),
            (0.0, d("n.pdf", Some(2))),
            (0.0, d("m.pdf", Some(2))),
        ]);
        let shape: Vec<(String, Option<u32>, Vec<u32>)> = grouped
            .into_iter()
            .map(|(_, d, more)| (d.path.to_string(), d.page, more))
            .collect();
        assert_eq!(shape.len(), 3);
        assert!(shape.contains(&("a.md".into(), None, vec![])));
        // Equal scores: the first page stands for the file.
        assert!(shape.contains(&("m.pdf".into(), Some(1), vec![2, 3])));
        assert!(shape.contains(&("n.pdf".into(), Some(2), vec![])));
    }
}
