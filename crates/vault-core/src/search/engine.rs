// SPDX-License-Identifier: AGPL-3.0-or-later
//! The search index on Tantivy (R-3.2.29): one document per note, per task and per page of a PDF
//! (R-3.2.48), BM25 over boosted fields, kept on disk in `.allmend/local/search/` where the vault is a folder, in memory
//! otherwise. Derived and per device: rebuilt when missing, unreadable or of another schema
//! version or language, and brought up to date note by note by content hash.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tantivy::collector::{Collector, SegmentCollector};
use tantivy::columnar::Column;
use tantivy::directory::MmapDirectory;
use tantivy::query::{
    AllQuery, BooleanQuery, BoostQuery, FuzzyTermQuery, Occur, PhraseQuery, Query, TermQuery,
};
use tantivy::schema::{
    FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing,
    TextOptions, Value as _,
};
use tantivy::tokenizer::{
    RemoveLongFilter, Stemmer as TantivyStemmer, TextAnalyzer, Token, TokenStream, Tokenizer,
};
use tantivy::{
    Index, IndexReader, IndexWriter, ReloadPolicy, Score, SegmentReader, TantivyDocument, Term,
};

use crate::paths::VaultPath;

use super::language::{Lang, lang_name};
use super::plan::{Piece, Plan, Term as PlanTerm};
use super::words::{MAX_WORD_BYTES, words};
use super::{Doc, NoteText, Storage};

/// The schema's version: a change of the fields, their analysis or the documents' content
/// raises it, so every device rebuilds its index (R-3.2.29). 2: `fold` normalises again after
/// lower case (`crate::model::fold`). 3: a document per PDF page (`page`, `file_text`,
/// `page_text`; R-3.2.48).
pub(crate) const SCHEMA_VERSION: u32 = 3;

/// What each indexing thread of a disk index may buffer before it flushes a segment (Tantivy's
/// minimum is 15 MB), and how many threads index and merge it.
const WRITER_BUDGET_PER_THREAD: usize = 20_000_000;
const WRITER_THREADS: usize = 2;

/// How big an index's writer is: its indexing threads, what each may buffer (`None`: Tantivy's
/// minimum) and its merge threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WriterSize {
    workers: usize,
    budget: Option<usize>,
    merge_threads: usize,
}

/// The writer for an index kept in `storage` on a machine with `cpus` cores. The one disk index
/// (the app's) gets up to [`WRITER_THREADS`] threads; an index in memory is one of many a
/// server keeps (an MCP session each), so it gets one indexing and one merge thread and the
/// smallest buffer.
fn writer_size(storage: Storage, cpus: usize) -> WriterSize {
    match storage {
        Storage::Disk => {
            let workers = cpus.clamp(1, WRITER_THREADS);
            WriterSize {
                workers,
                budget: Some(WRITER_BUDGET_PER_THREAD),
                merge_threads: WRITER_THREADS,
            }
        }
        Storage::Memory => WriterSize {
            workers: 1,
            budget: None,
            merge_threads: 1,
        },
    }
}

/// A prefix match scores this share of an exact match's boost, a one-edit match less.
const PREFIX_SHARE: f32 = 0.4;
const FUZZY_SHARE: f32 = 0.25;

/// The text fields, each indexed stemmed (`*_s`, with positions for phrases) and as written
/// (`*_w`, for prefix and one-edit matches), with its boost (R-3.2.29: note title, headings,
/// task title, tags, body, task description, path).
#[derive(Clone, Copy)]
struct TextField {
    stemmed: Field,
    written: Field,
    boost: f32,
}

#[derive(Clone)]
struct Fields {
    uid: Field,
    path: Field,
    task: Field,
    hash: Field,
    title: TextField,
    headings: TextField,
    task_title: TextField,
    tags: TextField,
    body: TextField,
    task_desc: TextField,
    path_words: TextField,
    /// A PDF page's number (0 for a note or task) and its text, stored for the snippet.
    page: Field,
    page_text: Field,
    file_text: TextField,
}

const STEMMED: &str = "allmend_stemmed";
const WRITTEN: &str = "allmend_written";
const NO_TASK: u64 = u64::MAX;
const NO_PAGE: u64 = 0;
/// The page of a PDF's marker: the one document kept of a PDF none of whose pages has text (a
/// scan), so a disk index read back still knows which version of it was taken in. It holds no
/// words and is never a hit.
const FILE_MARKER: u64 = u64::MAX;

fn schema() -> (Schema, Fields) {
    let mut b = Schema::builder();
    let stemmed = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(STEMMED)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let written = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(WRITTEN)
            .set_index_option(IndexRecordOption::Basic),
    );
    let mut text = |name: &str, boost: f32| TextField {
        stemmed: b.add_text_field(&format!("{name}_s"), stemmed.clone()),
        written: b.add_text_field(&format!("{name}_w"), written.clone()),
        boost,
    };
    let title = text("title", 10.0);
    let headings = text("headings", 6.0);
    let task_title = text("task_title", 5.0);
    let tags = text("tags", 4.0);
    let body = text("body", 2.0);
    let task_desc = text("task_desc", 1.5);
    let path_words = text("path", 1.0);
    // A PDF page ranks below a note's body, beside a task's description (R-3.2.48), so a note
    // about "invoice 4711" comes before the invoice that has the same words.
    let file_text = text("file_text", 1.5);
    let fields = Fields {
        uid: b.add_u64_field("uid", FAST | STORED | INDEXED),
        path: b.add_text_field("path", STRING | STORED),
        task: b.add_u64_field("task", STORED),
        hash: b.add_text_field("hash", STORED),
        title,
        headings,
        task_title,
        tags,
        body,
        task_desc,
        path_words,
        page: b.add_u64_field("page", STORED),
        page_text: b.add_text_field("page_text", STORED),
        file_text,
    };
    (b.build(), fields)
}

/// Splits text into the words of [`super::words`], so the index and the highlighting agree.
#[derive(Clone, Default)]
struct WordTokenizer {
    token: Token,
}

struct WordStream {
    tokens: std::vec::IntoIter<Token>,
    token: Token,
}

impl Tokenizer for WordTokenizer {
    type TokenStream<'a> = WordStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> WordStream {
        let tokens: Vec<Token> = words(text)
            .into_iter()
            .enumerate()
            .map(|(position, w)| Token {
                offset_from: w.span.start,
                offset_to: w.span.end,
                position,
                text: w.norm,
                position_length: 1,
            })
            .collect();
        WordStream {
            tokens: tokens.into_iter(),
            token: std::mem::take(&mut self.token),
        }
    }
}

impl TokenStream for WordStream {
    fn advance(&mut self) -> bool {
        match self.tokens.next() {
            Some(t) => {
                self.token = t;
                true
            }
            None => false,
        }
    }

    fn token(&self) -> &Token {
        &self.token
    }

    fn token_mut(&mut self) -> &mut Token {
        &mut self.token
    }
}

fn register(index: &Index, lang: Option<Lang>) {
    let drop_long = RemoveLongFilter::limit(MAX_WORD_BYTES + 1);
    let stemmed = match lang {
        Some(l) => TextAnalyzer::builder(WordTokenizer::default())
            .filter(drop_long.clone())
            .filter(TantivyStemmer::new(l.tantivy()))
            .build(),
        None => TextAnalyzer::builder(WordTokenizer::default())
            .filter(drop_long.clone())
            .build(),
    };
    index.tokenizers().register(STEMMED, stemmed);
    index.tokenizers().register(
        WRITTEN,
        TextAnalyzer::builder(WordTokenizer::default())
            .filter(drop_long)
            .build(),
    );
}

/// What the index holds of one note.
#[derive(Debug, Clone)]
struct Indexed {
    hash: String,
    uids: Vec<u64>,
}

/// The search index of one vault.
pub(crate) struct Engine {
    reader: IndexReader,
    writer: IndexWriter,
    fields: Fields,
    lang: Option<Lang>,
    storage: Storage,
    notes: HashMap<VaultPath, Indexed>,
    /// The PDFs, each with the content hash its pages were taken from.
    files: HashMap<VaultPath, Indexed>,
    docs: HashMap<u64, Doc>,
    next_uid: u64,
    dirty: bool,
    /// When it last took in a change (RFC 3339): kept with each commit as its payload, so a
    /// disk index read back in a new process still knows (R-3.3.76).
    updated: Option<String>,
}

/// The folder an index of this schema and language lives in, under `.allmend/local/`;
/// `None` when `search/` or that folder is a symbolic link or a file, so nothing is written or
/// deleted where a link points.
fn folder(local: &Path, lang: Option<Lang>) -> Option<PathBuf> {
    let name = format!("v{SCHEMA_VERSION}-{}", lang_name(lang));
    crate::vault::real_folder(local, ["search", name.as_str()])
}

impl Engine {
    /// The index for `lang`: on disk under `local` (`.allmend/local/`) when given, read back
    /// if it is there and usable, else built anew; in memory without `local`, or when the disk
    /// index cannot be opened or another process is writing it.
    ///
    /// # Errors
    /// Only when not even an in-memory index can be made.
    pub(crate) fn open(local: Option<&Path>, lang: Option<Lang>) -> tantivy::Result<Self> {
        if let Some(local) = local
            && let Some(dir) = folder(local, lang)
        {
            // Another process writing it (the CLI beside the app) or a folder that cannot be
            // used: this session searches an index in memory, which `index status` reports;
            // nothing is lost, the index is derived.
            if let Ok(engine) = Self::open_dir(&dir, lang) {
                remove_old_versions(local);
                return Ok(engine);
            }
        }
        Self::in_memory(lang)
    }

    fn in_memory(lang: Option<Lang>) -> tantivy::Result<Self> {
        let (schema, fields) = schema();
        Self::with_index(&Index::create_in_ram(schema), fields, lang, Storage::Memory)
    }

    fn open_dir(dir: &Path, lang: Option<Lang>) -> tantivy::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let (schema, fields) = schema();
        let open = || -> tantivy::Result<Index> {
            let directory = MmapDirectory::open(dir)?;
            let index = Index::open_or_create(directory, schema.clone())?;
            if index.schema() != schema {
                return Err(tantivy::TantivyError::SchemaError("another schema".into()));
            }
            Ok(index)
        };
        let index = match open() {
            Ok(index) => index,
            Err(tantivy::TantivyError::LockFailure(..)) => {
                return Err(tantivy::TantivyError::SystemError("locked".into()));
            }
            Err(_) => {
                // Unreadable or of another shape: start again from nothing.
                std::fs::remove_dir_all(dir)?;
                std::fs::create_dir_all(dir)?;
                Index::open_or_create(MmapDirectory::open(dir)?, schema)?
            }
        };
        let mut engine = Self::with_index(&index, fields, lang, Storage::Disk)?;
        if engine.load().is_err() {
            engine.clear()?;
        } else {
            engine.updated = index
                .load_metas()?
                .payload
                .and_then(|p| p.parse::<jiff::Timestamp>().ok())
                .map(|t| t.to_string());
        }
        Ok(engine)
    }

    /// Drops every document it holds, on disk too, so the notes are taken in anew (R-3.3.76).
    /// It holds the writer's lock, so no other process is using what it throws away.
    pub(crate) fn clear(&mut self) -> tantivy::Result<()> {
        self.writer.delete_all_documents()?;
        self.writer.commit()?;
        self.reader.reload()?;
        self.notes.clear();
        self.files.clear();
        self.docs.clear();
        self.dirty = false;
        self.updated = None;
        Ok(())
    }

    fn with_index(
        index: &Index,
        fields: Fields,
        lang: Option<Lang>,
        storage: Storage,
    ) -> tantivy::Result<Self> {
        register(index, lang);
        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let size = writer_size(storage, cpus);
        let options = tantivy::indexer::IndexWriterOptions::builder()
            .num_worker_threads(size.workers)
            .num_merge_threads(size.merge_threads)
            .maybe_memory_budget_per_thread(size.budget)
            .build();
        let writer = index.writer_with_options(options)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        Ok(Self {
            reader,
            writer,
            fields,
            lang,
            storage,
            notes: HashMap::new(),
            files: HashMap::new(),
            docs: HashMap::new(),
            next_uid: 0,
            dirty: false,
            updated: None,
        })
    }

    /// Reads what a disk index holds back into the maps.
    fn load(&mut self) -> tantivy::Result<()> {
        let searcher = self.reader.searcher();
        let f = &self.fields;
        for (ord, segment) in searcher.segment_readers().iter().enumerate() {
            for doc in segment.doc_ids_alive() {
                let ord = u32::try_from(ord).unwrap_or(u32::MAX);
                let d: TantivyDocument = searcher.doc(tantivy::DocAddress::new(ord, doc))?;
                let missing = || tantivy::TantivyError::InvalidArgument("a document".into());
                let uid = d
                    .get_first(f.uid)
                    .and_then(|v| v.as_u64())
                    .ok_or_else(missing)?;
                let path = d
                    .get_first(f.path)
                    .and_then(|v| v.as_str())
                    .and_then(|p| VaultPath::new(p).ok())
                    .ok_or_else(missing)?;
                let task = d
                    .get_first(f.task)
                    .and_then(|v| v.as_u64())
                    .ok_or_else(missing)?;
                let page = d.get_first(f.page).and_then(|v| v.as_u64());
                self.next_uid = self.next_uid.max(uid + 1);
                if page == Some(FILE_MARKER) {
                    let hash = d.get_first(f.hash).and_then(|v| v.as_str()).unwrap_or("");
                    self.files.insert(
                        path,
                        Indexed {
                            hash: hash.to_owned(),
                            uids: Vec::new(),
                        },
                    );
                    continue;
                }
                let page = page
                    .filter(|p| *p != NO_PAGE)
                    .map(|p| u32::try_from(p).unwrap_or(u32::MAX));
                let map = if page.is_some() {
                    &mut self.files
                } else {
                    &mut self.notes
                };
                let entry = map.entry(path.clone()).or_insert_with(|| Indexed {
                    hash: String::new(),
                    uids: Vec::new(),
                });
                entry.uids.push(uid);
                if let Some(h) = d.get_first(f.hash).and_then(|v| v.as_str()) {
                    h.clone_into(&mut entry.hash);
                }
                let task = (task != NO_TASK).then(|| usize::try_from(task).unwrap_or(usize::MAX));
                self.docs.insert(uid, Doc { path, task, page });
            }
        }
        Ok(())
    }

    pub(crate) fn lang(&self) -> Option<Lang> {
        self.lang
    }

    pub(crate) fn storage(&self) -> Storage {
        self.storage
    }

    /// Takes in a note's current text, unless the index already holds this version of it.
    pub(crate) fn upsert(&mut self, note: &NoteText<'_>) -> tantivy::Result<()> {
        if self
            .notes
            .get(note.path)
            .is_some_and(|i| i.hash == note.hash)
        {
            return Ok(());
        }
        self.remove(note.path);
        let f = self.fields.clone();
        let mut uids = Vec::with_capacity(note.tasks.len() + 1);
        let mut doc = TantivyDocument::default();
        let uid = self.uid(note.path, None, None);
        uids.push(uid);
        doc.add_u64(f.uid, uid);
        doc.add_text(f.path, note.path.as_str());
        doc.add_u64(f.task, NO_TASK);
        doc.add_u64(f.page, NO_PAGE);
        doc.add_text(f.hash, &note.hash);
        add(&mut doc, f.title, note.title);
        for h in &note.headings {
            add(&mut doc, f.headings, h);
        }
        for t in &note.tags {
            add(&mut doc, f.tags, t);
        }
        add(&mut doc, f.body, note.body);
        add(&mut doc, f.path_words, note.path.as_str());
        self.writer.add_document(doc)?;
        for task in &note.tasks {
            let mut doc = TantivyDocument::default();
            let uid = self.uid(note.path, Some(task.index), None);
            uids.push(uid);
            doc.add_u64(f.uid, uid);
            doc.add_text(f.path, note.path.as_str());
            doc.add_u64(f.task, task.index as u64);
            doc.add_u64(f.page, NO_PAGE);
            add(&mut doc, f.task_title, task.title);
            for t in &task.tags {
                add(&mut doc, f.tags, t);
            }
            add(&mut doc, f.task_desc, &task.description);
            self.writer.add_document(doc)?;
        }
        self.notes.insert(
            note.path.clone(),
            Indexed {
                hash: note.hash.clone(),
                uids,
            },
        );
        self.dirty = true;
        Ok(())
    }

    fn uid(&mut self, path: &VaultPath, task: Option<usize>, page: Option<u32>) -> u64 {
        let uid = self.next_uid;
        self.next_uid += 1;
        self.docs.insert(
            uid,
            Doc {
                path: path.clone(),
                task,
                page,
            },
        );
        uid
    }

    /// Takes in a PDF's pages as read from the file with content hash `hash` (R-3.2.48), unless
    /// the index already holds these pages of this version: one document per page with text,
    /// its words in `file_text`, the file's path in the path words; a PDF with no page of text
    /// gets its marker instead ([`FILE_MARKER`]).
    pub(crate) fn upsert_file(
        &mut self,
        path: &VaultPath,
        hash: &str,
        pages: &[crate::pdf::cache::PageText],
    ) -> tantivy::Result<()> {
        // A file read further has more pages: the version is the hash and the pages' count.
        let version = format!("{hash}:{}", pages.len());
        if self.files.get(path).is_some_and(|i| i.hash == version) {
            return Ok(());
        }
        self.remove_file(path);
        let f = self.fields.clone();
        let mut uids = Vec::with_capacity(pages.len());
        for p in pages.iter().filter(|p| !p.text.is_empty()) {
            let uid = self.uid(path, None, Some(p.page));
            uids.push(uid);
            let mut doc = TantivyDocument::default();
            doc.add_u64(f.uid, uid);
            doc.add_text(f.path, path.as_str());
            doc.add_u64(f.task, NO_TASK);
            doc.add_u64(f.page, u64::from(p.page));
            doc.add_text(f.hash, &version);
            doc.add_text(f.page_text, &p.text);
            add(&mut doc, f.file_text, &p.text);
            add(&mut doc, f.path_words, path.as_str());
            self.writer.add_document(doc)?;
        }
        if uids.is_empty() {
            // Not in `docs`: no search or snippet sees it, and it counts as no page.
            let uid = self.next_uid;
            self.next_uid += 1;
            let mut doc = TantivyDocument::default();
            doc.add_u64(f.uid, uid);
            doc.add_text(f.path, path.as_str());
            doc.add_u64(f.task, NO_TASK);
            doc.add_u64(f.page, FILE_MARKER);
            doc.add_text(f.hash, &version);
            self.writer.add_document(doc)?;
        }
        self.files.insert(
            path.clone(),
            Indexed {
                hash: version,
                uids,
            },
        );
        self.dirty = true;
        Ok(())
    }

    /// Drops a PDF's pages.
    pub(crate) fn remove_file(&mut self, path: &VaultPath) {
        if let Some(old) = self.files.remove(path) {
            for uid in old.uids {
                self.docs.remove(&uid);
            }
            self.writer
                .delete_term(Term::from_field_text(self.fields.path, path.as_str()));
            self.dirty = true;
        }
    }

    /// The PDFs it holds pages of.
    pub(crate) fn file_paths(&self) -> impl Iterator<Item = &VaultPath> {
        self.files.keys()
    }

    /// The version (content hash and pages read, `hash:pages`) the index holds of a PDF.
    pub(crate) fn file_version(&self, path: &VaultPath) -> Option<&str> {
        self.files.get(path).map(|i| i.hash.as_str())
    }

    /// The content hash of the version of a PDF whose pages it holds.
    pub(crate) fn file_hash(&self, path: &VaultPath) -> Option<&str> {
        self.files.get(path).and_then(|i| i.hash.split(':').next())
    }

    /// (PDFs, pages) indexed.
    pub(crate) fn file_counts(&self) -> (usize, usize) {
        (
            self.files.len(),
            self.files.values().map(|i| i.uids.len()).sum(),
        )
    }

    /// The stored text of a PDF's page, for its snippet.
    pub(crate) fn page_text(&self, path: &VaultPath, page: u32) -> Option<String> {
        let uid = self
            .files
            .get(path)?
            .uids
            .iter()
            .copied()
            .find(|u| self.docs.get(u).is_some_and(|d| d.page == Some(page)))?;
        let searcher = self.reader.searcher();
        let query = TermQuery::new(
            Term::from_field_u64(self.fields.uid, uid),
            IndexRecordOption::Basic,
        );
        let top = searcher
            .search(
                &query,
                &tantivy::collector::TopDocs::with_limit(1).order_by_score(),
            )
            .ok()?;
        let (_, address) = top.first()?;
        let doc: TantivyDocument = searcher.doc(*address).ok()?;
        doc.get_first(self.fields.page_text)
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }

    /// Drops a note and its tasks.
    pub(crate) fn remove(&mut self, path: &VaultPath) {
        if let Some(old) = self.notes.remove(path) {
            for uid in old.uids {
                self.docs.remove(&uid);
            }
            self.writer
                .delete_term(Term::from_field_text(self.fields.path, path.as_str()));
            self.dirty = true;
        }
    }

    /// The notes it holds.
    pub(crate) fn paths(&self) -> impl Iterator<Item = &VaultPath> {
        self.notes.keys()
    }

    /// Makes every change searchable and, on disk, durable.
    /// Makes what it took in searchable, `now` its last update, when anything changed.
    pub(crate) fn commit(&mut self, now: jiff::Timestamp) -> tantivy::Result<bool> {
        if !self.dirty {
            return Ok(false);
        }
        let now = now.to_string();
        let mut commit = self.writer.prepare_commit()?;
        commit.set_payload(&now);
        commit.commit()?;
        self.reader.reload()?;
        self.dirty = false;
        self.updated = Some(now);
        Ok(true)
    }

    /// When it last took in a change (RFC 3339), `None` before the first.
    pub(crate) fn updated(&self) -> Option<&str> {
        self.updated.as_deref()
    }

    /// (notes, tasks) indexed.
    pub(crate) fn counts(&self) -> (usize, usize) {
        let tasks = self.docs.values().filter(|d| d.task.is_some()).count();
        let pages = self.docs.values().filter(|d| d.page.is_some()).count();
        (self.docs.len() - tasks - pages, tasks)
    }

    /// The bytes the index takes (committed segments).
    pub(crate) fn bytes(&self) -> u64 {
        self.reader
            .searcher()
            .space_usage()
            .map_or(0, |u| u.total().get_bytes())
    }

    /// Every document matching the plan with its score; with `titles`, notes by title and path
    /// only (quick open, R-3.6.54). An empty plan matches every document, scored 0. A PDF's
    /// matching pages come as one entry (R-3.2.48): its best page (ties by page), with the others
    /// best first.
    pub(crate) fn search(
        &self,
        plan: &Plan,
        titles: bool,
    ) -> tantivy::Result<Vec<(Score, Doc, Vec<u32>)>> {
        let f = &self.fields;
        let fields: Vec<TextField> = if titles {
            vec![f.title, f.path_words]
        } else {
            vec![
                f.title,
                f.headings,
                f.task_title,
                f.tags,
                f.body,
                f.task_desc,
                f.path_words,
                f.file_text,
            ]
        };
        let query: Box<dyn Query> = if plan.is_empty() {
            Box::new(AllQuery)
        } else {
            all_of(&fields, &plan.text)
        };
        let searcher = self.reader.searcher();
        let found = searcher.search(query.as_ref(), &AllScored)?;
        let mut out = Vec::with_capacity(found.len());
        // Grouped by reference, so a file's thousands of pages cost no copies.
        let mut pages: Vec<(Score, &VaultPath, u32)> = Vec::new();
        for (score, uid) in found {
            let Some(d) = self.docs.get(&uid) else {
                continue;
            };
            match d.page {
                Some(_) if titles => {}
                Some(page) => pages.push((score, &d.path, page)),
                None if titles && d.task.is_some() => {}
                None => out.push((score, d.clone(), Vec::new())),
            }
        }
        for (score, path, best, more) in super::by_file(pages) {
            out.push((
                score,
                Doc {
                    path: path.clone(),
                    task: None,
                    page: Some(best),
                },
                more,
            ));
        }
        Ok(out)
    }
}

/// The query that matches documents holding every piece, in any of `fields`.
fn all_of(fields: &[TextField], pieces: &[Piece]) -> Box<dyn Query> {
    let must = pieces
        .iter()
        .map(|p| (Occur::Must, piece_query(fields, p)))
        .collect();
    Box::new(BooleanQuery::new(must))
}

/// The query of one piece: a word or a phrase in any of `fields`; for words joined by `or`,
/// any branch, each it matches adding to the score (R-3.2.29).
fn piece_query(fields: &[TextField], piece: &Piece) -> Box<dyn Query> {
    let any: Vec<(Occur, Box<dyn Query>)> = match piece {
        Piece::Word(t) => fields
            .iter()
            .flat_map(|tf| word_queries(*tf, t))
            .map(|q| (Occur::Should, q))
            .collect(),
        Piece::Phrase(phrase) => fields
            .iter()
            .map(|tf| {
                let terms = phrase
                    .iter()
                    .map(|t| Term::from_field_text(tf.stemmed, &t.stem))
                    .collect();
                let q: Box<dyn Query> =
                    Box::new(BoostQuery::new(Box::new(PhraseQuery::new(terms)), tf.boost));
                (Occur::Should, q)
            })
            .collect(),
        Piece::Any(branches) => branches
            .iter()
            .map(|b| (Occur::Should, all_of(fields, b)))
            .collect(),
    };
    Box::new(BooleanQuery::new(any))
}

/// The queries one word makes in one field: its stem exactly, scored by BM25; as a prefix if it
/// is the last word; at one edit if it is long enough (R-3.2.29).
fn word_queries(tf: TextField, t: &PlanTerm) -> Vec<Box<dyn Query>> {
    let mut out: Vec<Box<dyn Query>> = vec![Box::new(BoostQuery::new(
        Box::new(TermQuery::new(
            Term::from_field_text(tf.stemmed, &t.stem),
            IndexRecordOption::WithFreqs,
        )),
        tf.boost,
    ))];
    let written = Term::from_field_text(tf.written, &t.norm);
    if t.prefix {
        out.push(Box::new(BoostQuery::new(
            Box::new(FuzzyTermQuery::new_prefix(written.clone(), 0, true)),
            tf.boost * PREFIX_SHARE,
        )));
    }
    if t.fuzzy {
        out.push(Box::new(BoostQuery::new(
            Box::new(FuzzyTermQuery::new(written, 1, true)),
            tf.boost * FUZZY_SHARE,
        )));
    }
    out
}

fn add(doc: &mut TantivyDocument, tf: TextField, text: &str) {
    if !text.is_empty() {
        doc.add_text(tf.stemmed, text);
        doc.add_text(tf.written, text);
    }
}

/// Removes the index folders of older schema versions (best effort: one in use stays).
fn remove_old_versions(local: &Path) {
    let current = format!("v{SCHEMA_VERSION}-");
    let Ok(entries) = std::fs::read_dir(local.join("search")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let old = name
            .strip_prefix('v')
            .and_then(|rest| rest.split('-').next())
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|v| v < SCHEMA_VERSION);
        if old && !name.starts_with(&current) {
            // Best effort: a folder another process still has open is removed next time.
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Collects every matching document with its score, by our uid.
struct AllScored;

struct SegmentScored {
    uid: Column<u64>,
    out: Vec<(Score, u64)>,
}

impl Collector for AllScored {
    type Fruit = Vec<(Score, u64)>;
    type Child = SegmentScored;

    fn for_segment(&self, _ord: u32, segment: &SegmentReader) -> tantivy::Result<SegmentScored> {
        Ok(SegmentScored {
            uid: segment.fast_fields().u64("uid")?,
            out: Vec::new(),
        })
    }

    fn requires_scoring(&self) -> bool {
        true
    }

    fn merge_fruits(&self, fruits: Vec<Vec<(Score, u64)>>) -> tantivy::Result<Self::Fruit> {
        Ok(fruits.into_iter().flatten().collect())
    }
}

impl SegmentCollector for SegmentScored {
    type Fruit = Vec<(Score, u64)>;

    fn collect(&mut self, doc: tantivy::DocId, score: Score) {
        if let Some(uid) = self.uid.first(doc) {
            self.out.push((score, uid));
        }
    }

    fn harvest(self) -> Self::Fruit {
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_in_memory_gets_the_smallest_writer() -> tantivy::Result<()> {
        // A server keeps one in-memory index per MCP session: one indexing thread, one merge
        // thread, Tantivy's smallest buffer, however many cores there are.
        for cpus in [1, 2, 16] {
            assert_eq!(
                writer_size(Storage::Memory, cpus),
                WriterSize {
                    workers: 1,
                    budget: None,
                    merge_threads: 1
                }
            );
        }
        // The disk index uses up to two cores.
        assert_eq!(writer_size(Storage::Disk, 1).workers, 1);
        assert_eq!(
            writer_size(Storage::Disk, 16),
            WriterSize {
                workers: WRITER_THREADS,
                budget: Some(WRITER_BUDGET_PER_THREAD),
                merge_threads: WRITER_THREADS
            }
        );
        // Both open and index with these sizes.
        let mut engine = Engine::in_memory(None)?;
        assert_eq!(engine.storage(), Storage::Memory);
        engine.clear()
    }
}
