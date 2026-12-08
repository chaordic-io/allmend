---
title: PDF contents in search — the text of every PDF in the vault, found by page, read in the background
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-01
area: [queries, ux]
decisions: [docs/decisions/2026-12-02-pdf-text-is-read-with-lopdf-and-our-own-content-walk.md]
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

The product owner, in four messages on 2026-12-01:

1. "How much effort would it be to add PDF contents to search?"
2. "Another way of fixing the limits, is to scan PDF's last in a scan, and scan them in order of
   size, from small to large? I'm assuming a scan doesn't stop a search, just doesn't include them
   in the index?"
3. "If we add a time limit, can it do a partial scan? As in scan as much as possible of the file,
   rather than discard it entirely?"
4. "Let's write it up, and add it to the scope of pre-sync server."

The main session answered each one, and this proposal is built on those answers:
- The text is extracted in the core, in pure Rust, so the desktop app, the CLI, MCP and later the
  server share one implementation.
- Notes are indexed first. PDFs come after, smallest first.
- Search never waits for the scan. It answers from what is indexed so far.
- There is no size cap. Instead each file gets a time limit per pass and a memory limit. Extraction
  goes page by page, so a file that runs out of time keeps the pages it has read and resumes on a
  later pass.
- One bad page is skipped on its own. A file is never discarded for one page.
- The estimate given to the owner was about 1 to 1.5 days at the project's pace (about 2.5 to 3.5
  developer-days).
- Queue place (owner: "pre-sync server"): after the agent scorecards, before the publishing pass
  (`.agents/work/main.md`, row 11b).

This proposal schedules a narrowed form of step 2 of docs/proposals/search-and-rag.md ("Attachment
text"). The owner moved that step to "later" on 2026-11-27 and asks for its PDF part now (§4).

## Summary

- **PDF text is searchable** on the search page, through `allmend search` and through MCP `search`.
  A hit shows the file's name, the page and a snippet with the matched words highlighted. Opening a
  hit shows that page in the PDF viewer.
- **The core extracts the text, page by page.** The candidate library is `pdf-extract` (MIT) on
  `lopdf` (MIT), both pure Rust. The spike measures text quality and the cost of the dependency (§2,
  §6 step 1). The extracted text is a cache in `.allmend/local/extract/`, keyed by the file's content
  hash. So each PDF is read once, a copy in two folders is read once, and everything can be rebuilt
  from the files.
- **A background scan with a fixed order.** Notes come first, as today. Then PDFs, smallest first.
  Search answers from whatever is indexed so far, and PDFs appear in results as they are read.
  Settings → Search shows the progress ("Reading PDFs: 140 of 212") and `allmend index status`
  prints it.
- **Limits that keep pages.** There is no size cap. Each file gets a time limit per pass (30 s
  recommended, §Q2) and the extractor gets a memory limit (512 MB recommended).
  - A file that runs out of time keeps the pages read ("pages 1–400 of 1,000"). A later pass
    resumes at the next page, after the other PDFs have had their turn.
  - A page that hangs or runs out of memory is skipped on its own and listed. The rest of the file
    continues. A skipped page is not retried until the file changes.
- **The extractor runs out of process.** A stuck page can't be stopped inside the app's process,
  because a Rust thread can't be killed. `pdf-extract` also panics on input it doesn't expect (31
  `panic!` and 42 `unwrap()` in its `lib.rs`, §2). So on desktop and in the CLI the extraction runs
  in a helper process: the `allmend` binary itself, with a hidden subcommand. The desktop app
  already ships that binary as a sidecar. On the web it runs in a worker. The parent kills the
  helper or worker when a limit is hit.
- **Out of scope:**
  - OCR of scanned PDFs. It would add a model and a large native dependency (§4), and the owner
    already chose "OCR later, optional" (search-and-rag §Q5).
  - Encrypted PDFs. They are skipped and listed.
  - Exact reading order. PDFs with heavy layout (columns, tables) give text in an imperfect order.
    Search still finds the words; a phrase search across a column break may not.
- **The web build is open (§Q1).** (a) *(recommended)* the same Rust extractor compiled to WASM, in
  a worker: one implementation, but a larger download. The spike measures how much larger. (b)
  pdf.js, which the app already ships, extracts the text in its own worker: no new download, but two
  extractors.
- **About 10.5 h in seven steps** (§6), about 1.3 days at the project's pace (about 3 developer-days),
  including a 1.5 h spike that can stop the plan before any product code is written.

## Assumptions

None is taken silently. Every point a user would see that the request, the main session's answers,
the spec and the decisions leave open is a question in §Q, with a recommended answer.

Checked first: `discipline decisions search` for search, pdf, attachment, tantivy, "web build" and
wasm. Nothing turns this down. The proposal is bound by these:
- docs/proposals/search-and-rag.md (accepted). Its §3 already sketches this feature: extraction in the
  core, a cache keyed by content hash in `.allmend/local/extract/`, failures "skipped and listed in a
  'not indexed' report … never errors", hits that point at the file and page, and `--kind files`.
  Its §Q-a holds two answers this proposal keeps: OCR later and optional (5a), and only step 1
  scheduled, with steps 2–4 "later … until asked for again". This request asks for the PDF part of
  step 2 again.
- docs/decisions/2026-11-28-ranked-search-runs-on-tantivy-with-its-index-per-device-in-m.md: one
  Tantivy index per device in `.allmend/local/search/`, never synced. A schema change raises
  `SCHEMA_VERSION` and every device rebuilds.
- docs/decisions/2026-11-28-the-search-assumptions-of-step-1-are-confirmed-as-built.md: **the web
  build has no ranked index.** Tantivy needs threads for its incremental writer, so the web build
  searches with the suggestion search's matching (R-3.2.29). PDF pages join that matching on the web
  (§3.7).
- docs/decisions/2026-11-27-attachments-in-the-app-inline-images-pdf-previews-with-pdf-j.md: PDFs are
  untrusted input, drawn by pdf.js to a canvas only, with no text layer (R-3.6.37). This proposal
  doesn't change the viewer's safety rules. Going to a page only scrolls the viewer.
- docs/decisions/2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t.md: a PDF
  opens as a page at `#/notes/<path>` (R-3.6.63). A hit opens it there, at its page.
- CLAUDE.md: everything derived can be rebuilt from the files, and only vault-core parses vault
  content. A PDF is not vault markdown, but the same rule is kept on purpose: one extractor in the
  core that every client calls, and on the web either the same core compiled to WASM (§Q1 a) or the
  one named exception (§Q1 b).

## Purpose fit

Section 0 of docs/SPEC.md: one place for tasks and linked notes, worked on by people and agents. A
vault collects PDFs: contracts, invoices, papers, manuals. Today search finds a PDF only by a note that
links to it. Searching the PDFs' text makes the notebook the one place to look, which is the "one
place" in the problem statement. It also serves agents: MCP `search` returns the file and the page,
so an agent reads the right page instead of a whole file. Agents like Claude Code can read a PDF
themselves once they know where to look.

Nothing moves out of the files. The extracted text is a cache and the index entries are derived, both
per device and rebuildable (R-3.2.29). No non-goal is touched.

## 1. Current state

**Ranked search covers notes and tasks only.**
- The index has one document per note and one per task (crates/vault-core/src/search/engine.rs:1–4).
  - Fields: `uid`, `path`, `task`, `hash`, and seven boosted text fields (title, headings,
    task_title, tags, body, task_desc, path; engine.rs:89–144).
  - `SCHEMA_VERSION` is 2 (engine.rs:36). There is no field for a file or a page.
- `Engine::upsert` takes a `NoteText` and skips it when the content hash is unchanged
  (engine.rs:407). `search::Doc` is `{ path, task: Option<usize> }`
  (crates/vault-core/src/search/mod.rs:22–29).
- How notes are fed: `Session::search_changed` (crates/vault-core/src/session/search.rs:248) runs for
  every note the session re-reads (`paths.iter().filter(|p| p.is_markdown())`). `open_engine`
  (search.rs:278) catches the index up with every note when it opens.
- `Session::search` (search.rs:115):
  - It filters by `SearchScope::{All, Notes, Tasks}` (search.rs:134–138;
    crates/vault-core/src/session/api.rs:947).
  - Hits are `RankedHit { kind: HitKind::{Note, Task}, vault, path, line, title, snippet, highlights,
    score, task }` (api.rs:992–1021). There is no page.
  - `SearchIndexStatus` counts notes and tasks (api.rs:1038).
- Spec: R-3.2.29 (docs/SPEC.md:1083) names the fields and the boosts, the 50 ms search and 30 s
  rebuild targets at 10,000 notes and 50,000 tasks, and "Notes under `.allmend/` are never
  searched".
  - R-3.2.24 is the suggestion search.
  - R-3.2.28 is the index's own limits.
  - R-3.3.76 (SPEC.md:1605) is `allmend search … [--kind notes|tasks|all]`, MCP
    `search { query, kind?, limit? }` and `allmend index status|rebuild`.
  - R-3.6.54 (SPEC.md:2959): the one field, with notes (at most 10) then open tasks (at most 5).
  - R-3.6.55 (SPEC.md:2976): the search page, with hits grouped Notes and Tasks and a kind filter.
  - R-3.2.20 to R-3.2.29 have nothing about files.

**The web build searches without an index.** `search::engine` is compiled only off wasm32
(search/mod.rs:9). On wasm32, `candidates` (search.rs:344) calls `simple_candidates` (search.rs:357):
every word is a prefix match over the index's suggestion search (`Index::search`,
crates/vault-core/src/index/view.rs:922), and every hit scores 0, in path order (R-3.2.29, last
paragraph).

**Attachments are listed, not read.**
- `Session.files` is a `FileTable` of every file that is not a note and not under `.allmend/`
  (crates/vault-core/src/session/mod.rs:169; crates/vault-core/src/ops/resolve.rs:104; R-3.1.59).
- `reread_files` (crates/vault-core/src/session/attach.rs:109) records only whether a watched path
  **exists**. A PDF changed in place under the same name is not noticed as changed. PDF search needs
  a stamp and a content hash per PDF, as notes have (`Stamps`, mod.rs:153; `reread_into`,
  mod.rs:435).
- `file_kind` (crates/vault-core/src/session/files.rs:47) tells a PDF by its extension.
  `Session::read_file` (attach.rs:285) returns a file's bytes.

**The PDF viewer.**
- `app/src/shell/attachments/pdf.ts` loads pdf.js (`pdfjs-dist` 6.5.438, app/package.json:48)
  lazily, with one shared worker.
- `PdfPages` (app/src/shell/attachments/Attachments.tsx:379) draws every page, each when it scrolls
  into view (`PdfPage`, :259). It has no "scroll to page N".
- The notes route carries an optional `line` (app/src/routing/routes.ts:39) but no `page`.
- Drawing is canvas only, with no text layer (R-3.6.37, R-3.6.63, SPEC.md:2703, :3091).

**The helper binary already ships.** The desktop bundle includes the `allmend` CLI as a sidecar
(app/src-tauri/tauri.bundle.json:7, `externalBin: ["binaries/allmend"]`). Connect already runs it as
`allmend mcp`.

**Settings has no search section.** R-3.6.25 (SPEC.md:2588) lists vaults, agents, language, date
format and theme. Today only `allmend index status` reports on the index.

**Missing.**
- No text from any file that is not a note.
- No page in a hit.
- No way to open a PDF at a page.
- No background work in the session. Today the index catches up synchronously on the first search.
- No report of what could not be indexed.

## 2. Requirements and sources

**The extractor library.** Checked on crates.io, the crates' repositories and GitHub on 2026-12-01.
Each line says what was checked.

| Fact | Status |
|---|---|
| `pdf-extract` 0.12.1 (2026-09-16), licence MIT in its Cargo metadata, about 4.7 M downloads in the last 90 days, repository jrmuizel/pdf-extract: last push 2026-09-16, 83 open issues | checked (crates.io API, GitHub API) |
| The `pdf-extract` repository has **no LICENSE file** (its root lists `.github`, `Cargo.toml`, `README.md`, `corpus`, `examples`, `notes`, `src`, `tests`). `cargo deny` reads the Cargo metadata and passes, but MIT asks for its notice in copies, and the publishing pass needs the text | checked (GitHub contents API); **(verify)** with the author, or ship the standard MIT text with attribution |
| `pdf-extract` depends on `lopdf ^0.42` (default features off, `wasm_js` on), `adobe-cmap-parser 0.4` (MIT), `cff-parser 0.2` (MIT OR Apache-2.0), `encoding_rs`, `euclid ^0.20` (current: 0.22), `postscript ^0.14` (current: 0.21; Apache-2.0 OR MIT), `type1-encoding-parser 0.1` (MIT), `unicode-normalization`, `log` | checked (crates.io dependencies API) |
| `lopdf` is at 0.47.0 (2026-11-04, MIT, MSRV 1.88); `pdf-extract` pins 0.42, **five minor versions behind**. 0.42's dependencies: `aes`, `cbc`, `ecb`, `md-5`, `sha2`, `stringprep` (for encrypted files), `flate2`, `nom ^8`, `rand ^0.10`, `getrandom ^0.4`, `indexmap`, `rangemap`, `ttf-parser`, `weezl`, `thiserror`, `bitflags`, `itoa`; `rayon`, `chrono`, `jiff` and `time` are optional and off | checked (crates.io) |
| Licences of all of the above are MIT, Apache-2.0, or a choice of both; all are in deny.toml's `allow` list | checked for the direct and second-level crates listed; **(verify)** the full tree with `cargo deny check` in the spike |
| New duplicate versions beside the workspace's: `nom` 8 (workspace has 7.1.3), old `euclid` and `postscript` majors. deny.toml has `multiple-versions = "warn"`, so the gate passes but warns | checked against Cargo.lock; the exact duplicate set **(verify)** with `cargo tree -d` |
| Already in the workspace: `flate2`, `encoding_rs`, `unicode-normalization`, `aes`, `cbc`, `getrandom` 0.4, `rand` 0.10, `log`, `thiserror` 2, `indexmap` 2 | checked (Cargo.lock) |
| `pdf-extract` exposes `extract_text_from_mem_by_pages` (all pages at once) and `output_doc_page(doc, output, page_num)` (one page of a loaded `lopdf::Document`). The second gives page-by-page extraction | checked (src/lib.rs on master: lines 2323, 2389) |
| `pdf-extract`'s `lib.rs` has **31 `panic!` and 42 `unwrap()`**, many on font and encoding data it doesn't expect (for example `panic!("unsupported encoding …")`) | checked (grep of src/lib.rs on master) |
| `lopdf::Reader::read` loads every object in the cross-reference table before any page can be read (`load_objects_raw`, then `document.objects.insert` for each entry). So a large PDF costs its whole parse up front, and that cost is not split by page | checked (src/reader.rs on lopdf main); for 0.42 **(verify)** |
| `pdf-extract` and `lopdf` build for `wasm32-unknown-unknown` (lopdf has a `wasm_js` feature and a `wasm-bindgen-test` dev dependency; pdf-extract enables it) | **(verify)**: suggestive only, not built here; the spike builds it |
| Text quality on real PDFs (fonts with no ToUnicode map, CID fonts, ligatures, columns) | **(verify)** in the spike, on a corpus (§5) |
| Size added to the native binaries and to the web build's WASM | **(verify)** in the spike. For scale: the WASM in `crates/vault-wasm/pkg` today is 6.3 MB, 1.97 MB gzipped (build profile not checked); pdf.js's worker is 1.27 MB, 378 KB gzipped |

**Alternatives named for the spike** (all checked on crates.io on 2026-12-01; their quality is
**(verify)**):
- `hayro-syntax` and `hayro` 0.9.0. Apache-2.0 OR MIT, last push 2026-11-28, pure Rust: a PDF reader
  and rasteriser. Whether it extracts text, or exposes glyphs to a device we write, is **(verify)**.
  It is actively kept up, unlike pdf-extract.
- `pdf_oxide` 0.3.78. MIT OR Apache-2.0, pure Rust, text extraction is its main purpose; its claims
  are **(verify)**.
- `pdf` (pdf-rs) 0.10.0. MIT, a reader without its own text layout.
- `lopdf`'s own text extraction, without pdf-extract. Simpler and with fewer font cases.
- `pdfium-render` 0.9.6. MIT OR Apache-2.0, but it binds Google's PDFium, a C++ library of several
  MB per platform. That is not pure Rust and doesn't fit the web build.
- `mupdf` 0.8.0. AGPL-3.0 and a C library. Not in deny.toml's allow list.
- pdf.js `page.getTextContent()`, already shipped in the app (§Q1 b). Mozilla's extractor, tested on
  the web's PDFs.

**Other sources.**
- PDF 2.0, ISO 32000-2:2020, 9.10 "Extraction of text content" **(verify)**. Text is recovered from
  a font's ToUnicode map or its encoding. Without one there is no defined text, and the page reads
  as empty or as garbage. Scanned pages have no text at all, which is the OCR case.
- Killing a process: `std::process::Child::kill` on every desktop OS. A memory limit on the helper is
  per OS:
  - `setrlimit(RLIMIT_AS)` on Linux. It is not reliably enforced on macOS.
  - A Job Object on Windows.
  - `pre_exec` is `unsafe`, and the workspace has `unsafe_code = "forbid"` (Cargo.toml:81).
  So the mechanism is chosen in the spike (§3.4) **(verify)**.
- A web worker can be stopped with `Worker.terminate()`. A WASM module's memory can be capped with
  `WebAssembly.Memory`'s `maximum` (WebAssembly JS API) **(verify)**.
- CLAUDE.md and E9: no personal data in logs. File names are the user's, so logs carry a short hash
  of the content instead.

## 3. Design

### 3.1 What is indexed

- **Every PDF in the vault** (by `file_kind`, files.rs:47) that is not under `.allmend/`. That is the
  same set the notes tree lists (R-3.1.59), not only PDFs some note links to *(convention)*.
- **Not indexed:**
  - encrypted PDFs, with or without a user password (skipped, listed as "encrypted");
  - pages with no text (scans), counted as "no text" and not listed as failures;
  - other file types (§Q7).
- **One index document per page** *(convention)*, so a hit knows its page and BM25 scores the page,
  not a 1,000-page file as a whole. The new fields:
  - `page` (u64, stored, 1-based);
  - `file_text` (a `TextField`, stemmed and written, like `body`);
  - the file's name goes into the existing `path` words.
- **Boosts:** `file_text` is ranked below a note's body (1.5, beside the task description), so a
  note about "invoice 4711" ranks above the invoice PDF that has the same words *(convention, tuned
  in the golden tests)*. R-3.2.29's field list grows by one.
- **`search::Doc`** becomes `{ path, task: Option<usize>, page: Option<u32> }`. `SCHEMA_VERSION`
  goes to 3, so every device rebuilds once, which R-3.2.29 already allows. The rebuild takes notes
  from the files and PDF text from the cache, so no PDF is read again.

### 3.2 The extraction cache

- **Where:** `.allmend/local/extract/v1/<sha256 of the PDF's bytes>.json`, one file per distinct PDF
  *(convention: name and shape)*. `.allmend/local/` is never synced (01 "Layout",
  docs/spec/01-vault-format.md:13; R-3.4.22).
- **Shape:**

  ```json
  {
    "version": 1,
    "extractor": "pdf-extract 0.12.1",
    "pages": 1000,
    "read": [ { "page": 1, "text": "…" }, { "page": 2, "text": "" } ],
    "skipped": [ { "page": 417, "reason": "time" } ],
    "next": 401,
    "state": "partial"
  }
  ```

  - `state` is `partial`, `done`, `encrypted`, `unreadable` (the document itself can't be opened)
    or `too-large` (§3.4).
  - `next` is the page the next pass starts at.
  - A skipped page's `reason` is `time`, `memory` or `crash` (the extractor panicked or the helper
    died).
- **Keyed by content.** A PDF copied to two folders is read once. A renamed or moved PDF needs no
  work. A changed PDF is a new key, read from page 1, and its skipped pages get a fresh try ("not
  retried until the file changes"). An entry no PDF in any open vault refers to is removed on the
  next full scan *(convention)*.
- **Written atomically** (a temporary file, then a rename). Two processes (the app and the CLI)
  writing the same key write the same content, so a race is harmless. The CLI and MCP benefit from
  what the app read, and the other way round.
- **Rebuildable.** Delete the folder and everything is read again. `allmend index rebuild` keeps the
  cache. `allmend index rebuild --pdfs` empties it too *(convention)*.
- **Upgrades.** Raising the extractor (a new version, or a fix that improves text) raises `v1` to
  `v2`, so every PDF is read again in the background.

### 3.3 The scan

- **Order** (owner, 2026-12-01: "scan PDF's last … in order of size, from small to large"):
  1. Notes first, exactly as today: `open_engine` catches up every note before the first search
     answers (search.rs:278).
  2. Then a background pass over PDFs. It first takes in every PDF whose cache entry is `done`; that
     is cheap and needs no extraction.
  3. Then it extracts the rest, smallest first. Ties are broken by path.
- **Search never waits** (owner: "I'm assuming a scan doesn't stop a search"). A search answers from
  the index as it is. Every PDF read commits to the index (at most once a second *(convention)*), so
  hits appear while the scan runs.
- **Passes:**
  - Each pass gives every PDF that still has unread pages its turn, smallest first, with the time
    limit per file.
  - A file that hits the limit keeps its pages and goes to the back.
  - The next pass starts when the last one ends. Partly read files resume at `next`.
  - The scan stops when every PDF is `done`, `encrypted`, `unreadable` or `too-large`, and starts
    again when a PDF is added or changed.
- **Change detection.** PDFs get what notes have: a stamp (size and modified time) per path, and the
  content hash when the stamp changes. This extends `reread_files` (attach.rs:109), which today
  records only existence. A watcher event for a PDF queues it. Removing a PDF drops its pages from
  the index.
- **Where it runs:**
  - In the desktop app and stdio MCP: a background thread owned by the session, which runs the
    helper processes.
  - In a one-shot CLI command (`allmend search`): no extraction. It answers from the cache, so it
    never waits. `allmend index update` runs the scan to the end in the foreground and prints the
    progress.
  - On the web: in a worker (§3.7).
- **Priority.** The scan runs one helper at a time, at the OS's normal priority *(convention)*. The
  spike measures whether a 200-PDF vault slows typing. If it does, the helper runs at a lower
  priority.

### 3.4 Limits and the helper process

- **The helper.** `allmend __extract-pdf` is a hidden subcommand: not in `--help`, not in the agent
  guide.
  - It reads the PDF's bytes from standard input, with the first page to read and the limits as
    arguments.
  - It writes one JSON line per page to standard output: `{"page":12,"text":"…"}`, or
    `{"page":12,"skipped":"crash"}` when a page panicked. A panic is caught per page with
    `catch_unwind`.
  - It ends with `{"done":true,"pages":1000}`.
  - It has no network access and writes no files. Only the parent writes the cache.
  - The desktop app runs the bundled sidecar; the CLI and MCP run their own binary
    (`std::env::current_exe`).
- **Why a process, not a thread.** A page that loops forever can't be stopped in a thread. A stack
  overflow or an allocation failure aborts the whole process. With a process, the parent kills the
  helper, keeps every page that arrived, and starts a new helper at the next page.
- **The limits.** Values: §Q2.
  - **Time per file per pass:** 30 s. When it runs out, the parent kills the helper and the file
    keeps its pages. This is not a skip.
  - **Time per page:** 10 s with no new page arriving. The page is skipped (`time`) and a new helper
    starts at the next page.
  - **Memory:** 512 MB for the helper. A page that runs over is skipped (`memory`).
  - **Opening the document:** lopdf parses the whole document before page 1 (§2), so opening has
    its own limit of 60 s. A PDF that can't be opened within 60 s (or within the memory limit) is
    `too-large` and listed. This is the one case where a whole file goes unread, because there is no
    page to keep yet. It is retried when the file changes, or by `allmend index update --retry`.
- **How the memory limit is enforced** *(convention, chosen in the spike)*. The candidates, in order:
  1. the parent polls the helper's resident memory and kills it over the limit (Linux `/proc`;
     macOS and Windows through a small, already-vetted crate);
  2. OS limits (Linux `RLIMIT_AS`, a Windows Job Object). These need FFI and `unsafe`, which the
     workspace forbids, so they would come through a crate.
  The spike picks one and runs `cargo deny` on it.
- **Overhead.** Starting a process costs a few milliseconds per file on Linux and more on Windows
  **(verify in the spike)**. To keep that small, one helper reads PDFs one after another until a
  limit is hit *(convention)*.

### 3.5 Hits, the API, the CLI and MCP

- **`HitKind::File`.** `RankedHit` gets `page: Option<u32>`.
  - For a file hit: `title` is the file's name, `line` is 0, and `snippet` and `highlights` come
    from the page text through the existing `snippet` module.
  - `SearchScope` gets `Files`.
  - Several pages of one file: §Q4.
- **Filters.** Query-language terms that only tasks have leave no file hits, as they leave no notes
  (R-3.2.29). The search page's folder filter and `in:` match the PDF's folder. Tags and `project:`
  match a PDF by its folder's project (R-3.2.21) *(convention)*.
- **`SearchIndexStatus`** gets:
  - `pdfs: { total, done, partial, pending, skipped_pages, unreadable: [{ path, state }] }`;
  - `scanning: bool`.
- **CLI:**
  - `allmend search --kind notes|tasks|files|all`. A file hit prints `path p.12  snippet`.
  - `allmend index status` adds "PDFs: 140 of 212 read (3 partly, 2 encrypted, 1 too large to open;
    5 pages skipped)" and, with `--json`, the lists.
  - `allmend index update [--retry]` runs the scan in the foreground.
- **MCP `search`:**
  - `kind` takes `files`.
  - A hit carries `page`.
  - The tool description says that PDF hits come with a page, and that PDFs still being read are
    missing from the results.
- **The agent guide** (crates/vault-core/src/vault/guide.rs) gets one line: "Search also finds text
  in PDFs: a hit gives the file and the page."

### 3.6 The app

- **The search page** (R-3.6.55):
  - File hits form a group "Files" after Notes and Tasks (§Q3).
  - Each row shows a PDF mark, the file's name, "Page 12" and the snippet with the highlights.
  - The kind filter gets "Files" (§Q5).
  - While the scan runs, one quiet line under the field reads "Still reading PDFs (140 of 212):
    some may be missing." It links to Settings → Search (§Q6).
- **The one field** (R-3.6.54): §Q3.
- **Opening a hit.**
  - The route `#/notes/<path>?page=12` opens the PDF's page (R-3.6.63), and `PdfPages` scrolls to
    page 12. Today a page holds an assumed A4 shape until it is drawn (Attachments.tsx:251), so a
    PDF with other page sizes would land off target. The viewer reads the page sizes first (pdf.js
    gives them without drawing) *(convention)*.
  - The matched words are not highlighted on the page, because the viewer has no text layer by
    design (R-3.6.37). The snippet in the hit is the highlight.
  - `Mod+Enter` opens the PDF beside the open note, as for notes.
- **Settings → Search**, a new section after the agents, with one block per mounted vault:
  - "Notes and tasks: 1,204 notes, 3,410 tasks."
  - "PDFs: 140 of 212 read" with a progress bar while the scan runs, and "All 212 PDFs read" after.
  - A "Not fully read" list (§Q6): each file with its state ("pages 1–400 of 1,000, continuing",
    "page 417 skipped: took too long", "encrypted", "too large to open"), and Open. A file opens at
    its first skipped page.
  - "Read PDFs again" empties the cache for this vault's PDFs, after a confirmation that says how
    many there are.
  - The switch "Search inside PDFs" (§Q8; removed: the owner answered (b), no switch).
- **The web build:** the same section. Progress comes from the worker.

### 3.7 The web build (§Q1)

- **(a) recommended: the Rust extractor in a worker.**
  - The extractor is compiled to WASM. Either it goes in the same `vault-wasm` module run a second
    time inside a worker, or it is a separate small module (`pdf-wasm`) with only the extractor.
    The spike measures both.
  - The worker gets the bytes and returns pages. It is terminated at the time limits, and its WASM
    memory has a `maximum` for the memory limit.
  - One implementation everywhere, the same text on every device, and the server later uses the
    same code.
  - The cost is the download, loaded only when a vault has PDFs and only into the worker. The spike
    reports it in KB gzipped.
- **(b) pdf.js `getTextContent()`** in pdf.js's existing worker (pdf.ts).
  - No new download, and pdf.js reads more PDFs well than young Rust libraries do.
  - But it is a second extractor: different text for the same PDF on the web and on desktop, and a
    second set of tests. It also breaks the "one implementation in the core" rule, so it would need
    a decision.
- **Either way:**
  - The web has no ranked index (decision 2026-11-28-the-search-assumptions-…), so PDF pages join
    the simple search: every word a prefix, hits scored 0, in path order (R-3.2.29).
  - The cache lives where the web vault's local data lives. If that storage has no local folder,
    the cache is kept in IndexedDB beside the write-ahead copy *(convention, settled in step 5)*.

### 3.8 Logs, traces and metrics (E9)

- **Expected outcomes are logged at `debug`**, never `error`, with a short content hash and never a
  file name: a skipped page, an encrypted or unreadable PDF, a file that ran out of time, a helper
  killed at a limit. They are a malformed input's normal ends.
- **`error`** is only for a helper that can't be started at all (a missing sidecar), a cache that
  can't be written, or an index commit that fails. Each is reported once, where it is handled.
- **Spans:** one per pass and one per file, with the number of pages, the time and the outcome.
- **Counters:** PDFs read, pages read, pages skipped by reason, helpers killed.
- **Tests:**
  - A test of the skip path asserts that no error is logged.
  - A test of a missing helper asserts its one error.

### 3.9 Localisation

New catalogue keys in all 12 locales, written natively (CLAUDE.md):
- the "Files" group and the kind filter's "Files";
- "Page {n}";
- the scan line on the search page;
- Settings → Search: the counts, the progress, the states of the "Not fully read" list, "Read PDFs
  again" and its confirmation, and the switch.

Numbers ("140 of 212", "pages 1–400 of 1,000") are formatted with `Intl.NumberFormat`, never by hand.
"PDF" stays "PDF". de-CH writes "ss", never ß. The CLI's output stays English, as today.

## 4. Options considered

**Scope against search-and-rag step 2.** That step bundles text files, PDF, OOXML and OpenDocument
for ½ day.
- *PDF only, done properly (limits, partial reads, progress)*: chosen, because it is what the owner
  asked for.
- *All of step 2 now*: other formats are §Q7. OOXML needs a `zip` crate the workspace doesn't have.

**Where the text comes from:**
- *In the core, in Rust, page by page, in a helper process*: chosen. One implementation for the
  desktop app, the CLI, MCP and later the server.
- *pdf.js everywhere* (the desktop app's webview included): turned down. The CLI and MCP have no
  JavaScript, so agents' `allmend search` would not see PDFs.
- *A native library (PDFium, MuPDF)*: turned down. Several MB per platform, C++ or C, no web build,
  and MuPDF is AGPL-only and outside deny.toml's allow list.

**Limits** (owner: "Another way of fixing the limits"):
- *A size cap*: turned down. A 200 MB scan-free manual is often easy to read, while a 2 MB PDF with
  broken fonts can hang. Size predicts the cost badly.
- *Time and memory limits with partial reads* (owner: "scan as much as possible of the file, rather
  than discard it entirely"): chosen.
- *A thread with a time-out*: turned down. A thread can't be killed in Rust, so a stuck page would
  hold a thread and its memory until the app quits.

**The index document:**
- *One per page*: chosen. It gives the page for free and a fair BM25 score.
- *One per file with page offsets*: turned down. It needs a second lookup for the page, and a long
  file outranks a short one on word count alone.

**OCR:** out of scope (search-and-rag §Q5: later, optional). Tesseract would mean a C++ library and
its language data, tens of MB. An ONNX OCR model is a similar size, plus a runtime. Both are slow,
and both would be a new liability (E6) for one kind of file.

## 5. Tests and verification

- **The extractor wrapper (vault-core):**
  - A golden corpus in `crates/vault-core/tests/pdf/`: PDFs we make or that are freely licensed,
    each with its expected text per page. The corpus covers a simple text PDF, two columns, a CID
    font with a ToUnicode map, a font without one, ligatures, a scanned page (expects no text), an
    encrypted file, a truncated file, a 1,000-page file, and a page built to loop or allocate without
    end (from pdf-extract's issues).
  - The test asserts the text, the page numbers and the states.
- **Property tests (proptest):**
  - The cache round-trips (write, then read, changes nothing).
  - Resuming at `next` after any cut gives the same pages as one uninterrupted run, for any cut
    point on the corpus.
  - The scan order is by size, then path, for any set of files.
  - A skipped page never stops the pages after it.
- **Fuzz (cargo-fuzz):**
  - A target that feeds arbitrary bytes to the helper's page loop. It must end with pages, skips or
    a state, and never hang past the limit.
  - A target for the parent's reader of the helper's output: any bytes, and no panic.
- **Helper process (real processes, no mocks, E5):**
  - Kill at the file limit, and the pages are kept.
  - Kill at the page limit, and the page is skipped while the next ones are read.
  - The memory limit trips on the allocating fixture.
  - A crash mid-file resumes at the next page.
  - A missing helper gives one error log.
  - These run on Linux, macOS and Windows in CI's matrix.
- **The index:**
  - Schema 3 rebuilds from the files plus the cache, and equals the incremental index (the existing
    property, extended to files).
  - A file hit has its page and a snippet with highlights.
  - `kind: files` works, and task-only filters drop file hits.
  - A changed PDF replaces its pages. A removed one leaves no hit.
  - Performance: R-3.2.29's 50 ms holds with 1,000 PDFs and 50,000 pages in the index, in a
    release build (without coverage, decision 2026-11-30-timing-claims-…).
- **Search never waits:** a search made while the scan is running answers within R-3.2.29's time
  and includes the PDFs read so far.
- **CLI and MCP:**
  - `allmend search --kind files`, `allmend index status [--json]` and `allmend index update`, with
    the exit codes.
  - MCP `search` with `kind: "files"` and `page`.
  - The guide test covers the new line.
- **App (vitest and Testing Library):**
  - The Files group and its row.
  - The `page` route parses and serialises (routes.test.ts, with a fast-check round trip as the
    other routes have).
  - The viewer scrolls to the page.
  - Settings → Search shows progress, the lists and the switch.
  - The scan line on the search page.
- **i18n:** the completeness check covers the new keys in 12 locales.
- **e2e (Playwright, desktop and web):**
  - Add a PDF to a vault, search a word from its page 3, open the hit, and the viewer shows page 3.
  - Settings → Search shows "1 of 1 read".
- **Spike evidence** (step 1, written into the decision):
  - the corpus results per library;
  - `cargo deny check` on the new tree;
  - the binary and WASM size growth;
  - helper start cost per OS;
  - time and peak memory to open the 1,000-page PDF.

## 6. Build steps

Queue place: pre-sync-server scope, after the agent scorecards (and their test build), before the
publishing pass (owner, 2026-12-01; `.agents/work/main.md` row 11b). Each step gates on its own.

| # | Step | Estimate |
|---|---|---|
| 0 | Decisions (the §Q answers or assumptions; the extractor library; `.allmend/local/extract/`), spec edits (R-3.2.29's fields, hits, the scan, the web build paragraph; R-3.3.76 `--kind files`, `index status`/`update`; R-3.6.54, R-3.6.55, R-3.6.63 `page`; R-3.6.25 Settings → Search; a new R-3.2.x for extraction and limits; 01 "Layout" `local/extract/`; 03 CLI and MCP; 06 "Search"), the work file | 0.5 h |
| 1 | **Spike** (throwaway branch, no product code): build the golden corpus; run pdf-extract, lopdf alone, hayro and pdf_oxide on it; `cargo deny check` and `cargo tree -d` on each; build for wasm32 and measure the gzipped growth (both layouts of §3.7 a); measure the helper's start cost on Linux (macOS and Windows through CI); time and peak memory to open the 1,000-page file; choose the memory-limit mechanism. **Stop point:** if no library reads the corpus acceptably, or the WASM growth is over ~1 MB gzipped, report to the owner before step 2 | 1.5 h |
| 2 | Core: the extractor wrapper (page by page, panics caught per page), the cache (shape, atomic writes, clean-up), PDF stamps and hashes in the session, the scan (order, passes, resume, skips, change events), schema 3 with page documents, `HitKind::File`, `page`, `SearchScope::Files`, `SearchIndexStatus.pdfs`; tests, properties and the fuzz targets | 3 h |
| 3 | The helper: `allmend __extract-pdf`, its line protocol, the three limits and killing, the parent side for the desktop app (the sidecar), stdio MCP and the CLI; `allmend index update [--retry]`, `index status`, `search --kind files`; MCP `kind` and `page`; the guide line; process tests on three OSes | 2 h |
| 4 | App: the Files group and row, the `page` route and the viewer's scroll to page, the one-field rows (§Q3), the kind filter, the scan line, Settings → Search (progress, lists, Read again, switch); tests | 2 h |
| 5 | Web: the extractor in a worker per §Q1 (Rust WASM or pdf.js), its limits (terminate, memory maximum), the cache in the web vault's storage, PDF pages in the simple search; tests | 1 h |
| 6 | The 12 catalogues written natively; e2e journeys on desktop and web; screenshots; the review loop on the touched units; README claims | 0.5 h |
|   | **Total** (about 1.3 days at the project's pace; about 3 developer-days) | **10.5 h** |

## Q. Questions for the user

Each recommended answer is built as an assumption unless the owner answers first. It is written into
the spec marked as assumed on 2026-12-01 (confirmed 2026-12-08) and listed in the work file.

**How it works**

1. **How the web build reads PDFs.** (a) *(recommended)* The same Rust extractor, compiled to WASM
   and run in a worker. One implementation, so the same text and the same limits on every device.
   It adds a download that the spike measures, loaded only when a vault has PDFs. If the growth is
   over about 1 MB gzipped, the spike stops and asks you again. (b) pdf.js, already shipped,
   extracts the text in the worker it already has. No new download and mature extraction, but two
   extractors that can give different text for the same file, and an exception to "one
   implementation in the core". (c) No PDF search on the web until app sync brings a server-side
   index.
2. **The limits' values.** (a) *(recommended)* 30 s per file per pass, 10 s for one page with no
   progress, 512 MB of memory for the extractor, and 60 s to open a document. Fixed, not in
   Settings. (b) The same, but adjustable in Settings → Search. (c) Other values (say which).
3. **Where PDF hits show.** (a) *(recommended)* The search page gets a separate "Files" group after
   Notes and Tasks. The one field (`Mod+K`) shows up to 3 file hits after the tasks, in a "Files"
   group. (b) Search page only. The one field stays notes, tasks and commands. (c) Mixed into the
   Notes group by score, with a PDF mark.
4. **Several matching pages in one PDF.** (a) *(recommended)* One row per file at its best page, with
   "and 4 more pages". Expanding the row lists them, each opening its page. (b) One row per page
   (a long PDF can fill the list). (c) One row per file, with no page list.
5. **Filtering to files.** (a) *(recommended)* The search page's existing kind filter gets "Files",
   and the CLI and MCP get `kind: files`. There is no new query-language term. (b) Also a query
   term, `is:file` or `kind:file`, usable in saved views. (c) No filter: files are always mixed in.
6. **Where progress and unread files show.** (a) *(recommended)* Settings → Search per vault: the
   progress ("Reading PDFs: 140 of 212"), then a "Not fully read" list with each file's state
   (partly read and continuing, pages skipped, encrypted, too large to open) and Open. While the
   scan runs, the search page shows one quiet line, "Still reading PDFs (140 of 212): some may be
   missing", linking there. `allmend index status` prints the same. (b) The same, plus lint
   information-level notes for skipped pages and unreadable files (`allmend lint` would list
   them). (c) Settings only, nothing on the search page.
7. **Other file types.** (a) *(recommended)* PDFs only in this round. Plain text files (`.txt`,
   `.csv`, `.log`) follow as a small step when you ask (about 0.5 h, no new dependency). Office and
   OpenDocument files (`.docx`, `.pptx`, `.xlsx`, `.odt`) come later (about 1 day: a `zip`
   dependency and a text reader per format). (b) PDFs and plain text files now (+0.5 h). (c) PDFs,
   plain text and Office files now (+1 day).
8. **Whether reading PDFs is on by default.** (a) *(recommended)* On, with a per-device switch "Search
   inside PDFs" in Settings → Search. Turning it off stops the scan and removes PDF pages from this
   device's index. The cache stays until "Read PDFs again". (b) On, with no switch. (c) Off until
   turned on per device.

**Agents**

9. **Whether agents can read a PDF's text through Allmend** (search-and-rag's `allmend text` and MCP
   `read_file_text`). (a) *(recommended)* Not now. A hit gives the path and the page, and agents
   such as Claude Code read PDFs themselves. It is a small step later, because the cache already
   holds the text. (b) Now: `allmend text <file> [--page N]` and an MCP tool, read-only tokens
   allowed (+1 h).

## Q-a. Answers

Accepted for the pre-sync-server scope by the product owner on 2026-12-01 ("Let's write it up, and
add it to the scope of pre-sync server."). The owner was away while it was built; their standing
rule (USER.md, "Autonomous mode") is that every open question takes the recommended answer, built
as an assumption. **Of §Q1–9 the owner has answered §Q8** (2026-12-02); the others are written
into the spec marked as assumed on 2026-12-02 (confirmed 2026-12-08) (R-3.2.48, R-3.3.76, R-3.6.54, R-3.6.55,
R-3.6.135):

1. **Assumed (a):** the same Rust extractor compiled to WASM, in a worker. The spike measured the
   download: 709 KB gzipped as its own module (`crates/pdf-wasm`), loaded only into the PDF
   worker, under the ~1 MB stop point (decision 2026-12-02-pdf-text-is-read-with-lopdf-and-our-own-content-walk).
2. **Assumed (a):** 30 s per file per pass, 10 s per page with no progress, 512 MB, 60 s to open;
   fixed, not in Settings.
3. **Assumed (a):** a "Files" group on the search page after Notes and Tasks; up to 3 file hits in
   the one field after the tasks.
4. **Assumed (a):** one row per file at its best page, with "and N more pages" listing the others.
5. **Assumed (a):** the kind filter's "Files" and `kind: files`; no query-language term.
6. **Assumed (a):** Settings → Search per vault (progress, "Not fully read"), the search page's one
   line while PDFs are read, and `allmend index status`.
7. **Assumed (a):** PDFs only in this round.
8. **Answered (b) by the product owner, 2026-12-02:** "PDF search should be on, just like notes and
   tasks. Why would it be off?" PDFs are always read, with no switch; the switch built on the
   assumed (a) was removed, and a `settings.json` an earlier build kept is ignored (decision
   2026-12-02-pdf-search-is-always-on-with-no-switch).
9. **Assumed (a):** agents read PDF text through Allmend only by search; no `allmend text` or
   `read_file_text` now.

## Built

Built on 2026-12-02 (steps 0–6, the e2e journeys written and left for the main session to run).
The spike chose **lopdf 0.47 with our own content walk** over the candidate pdf-extract, which loses
text shown with the `'` and `"` operators and aborts its process on two hostile inputs; the
measurements are in the decision. Conventions taken during the build, so they can be revisited:

- **Where things are.** `vault_core::pdf` (`extract`, `protocol`, `helper`, `runner`, `cache`,
  `scan`), the session's side in `session/pdfs.rs` (`pdf_plan`, `pdf_record`, `pdf_take_in`,
  `run_pdf_pass`, `PdfScanner`); `allmend __extract-pdf`; `crates/pdf-wasm` and
  `app/src/core/pdfScan.ts` and `pdfWorker.ts` for the web; the IndexedDB cache beside the
  write-ahead copy in `crates/vault-wasm/js/src/pdfCache.ts`.
- **The memory limit** is the helper's own watchdog (exit code 86), not the parent polling it:
  one mechanism on every OS, no `unsafe` (§3.4's candidates; decision).
- **The file's time** counts from the moment its document opened, so a slow open doesn't eat a
  file's turn; a reopen after a skipped page counts towards it.
- **Hits.** `RankedHit.page` and `RankedHit.more_pages` (the other matching pages, best first);
  the file's name is its title and its line is 0. The index groups a file's pages before the hits
  are sorted and filtered, so 50,000 pages cost about 1,000 entries (R-3.2.29's 50 ms held at
  41 ms worst with 1,000 PDFs and 50,000 pages beside 10,000 notes and 50,000 tasks).
- **Filters on a PDF:** `in:` and the folder filter by its folder, `project:` by its folder's
  project, `vault:`; every other term never matches a PDF (no tags or title of its own).
- **The status** is `pdfs { enabled, total, done, partial, pending, skipped_pages, pages,
  not_read }` and `scanning` on `SearchIndexStatus`; `not_read` lists partly read, skipped,
  encrypted, unreadable and too-large PDFs, each with `read_to` and its skipped pages.
- **Change detection.** No stamp is kept on the session's file table: each pass compares each PDF's
  stamp with `paths.json` and hashes only those that changed; the desktop watcher and the web
  refresh wake the scan when a PDF changed, and an idle scan looks again every 30 s.
- **A one-shot command** right after a pass (a stamp not yet settled) hashes a PDF to report its
  state, as a pass would.
- **The switch** (per vault on each device, in `.allmend/local/extract/settings.json`) was built
  on the assumed §Q8 (a), then removed when the owner answered (b): PDFs are always read.
- **A page without text** is read (counted, cached) but not indexed.
- **Dutch** writes "pdf" in running text, as its catalogue already did; the mark on a hit says
  "PDF" in every locale.
- **Metrics.** Neither the CLI nor the app exports OpenTelemetry metrics yet; the pass and each
  file are `debug` spans with the file's short hash, and the counts the proposal names (PDFs and
  pages read, pages skipped by reason) are in the index status rather than in counters.
- **Not built:** helper start cost on macOS and Windows (measured by CI's matrix when it runs the
  process tests); whether a 200-PDF scan slows typing (§3.3 "Priority"; the helper runs at normal
  priority).
