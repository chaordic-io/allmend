---
title: Search — full text (notes, tasks, attachments), semantic search and "Ask your vault" with your own key
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [queries, ux]
decisions: []                # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. Statements about third-party behaviour marked **(verify)** must be checked before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Another thing, probably not yet considered: Search, for tasks, and for notes. Any ideas around this?"
Then: "I am actually thinking one step further: if we want to have full-text search of notes,
attachments (if PDF, Word, PPT, any txt file format) + be able to Bring Your Own Key, to enhance it
with RAG. Actual proper TF-IDF search with a search library (think one exists for Rust?) would be
useful. Search index can live in the vault as files. Spitball with me." Then, asked to write it up:
"yes" (product owner, 2026-11-27).

## Summary

1. **Search in the app** (none today): `Mod+O` quick open (notes by title/path, recent first);
   `Mod+Shift+F` search, or a field atop the sidebar, with results grouped Notes / Tasks / Files,
   snippets with highlighted words, filters (kind, vault, folder or project, To do · Done · All),
   query terms in the same box (`invoice #work due:thisweek`), and "Save as view"; `Mod+F` find and
   replace in the open note.
2. **Proper full-text ranking with Tantivy** (Rust, Lucene-like, MIT): BM25, phrases, prefix and
   fuzzy matching, field boosts (title > headings > body > attachment text), Snowball stemming for
   all 12 UI languages, highlighted snippets. The index is per device in `.mimirbase/local/search/`:
   derived, never synced, rebuilt from the files at any time, updated incrementally from the watcher.
3. **Attachments' text**, extracted in the core and cached by content hash
   (`.mimirbase/local/extract/<hash>.txt`): text-like files, PDF, Word / PowerPoint / Excel
   (`.docx/.pptx/.xlsx`), OpenDocument; results point at the file and page.
4. **Semantic search**: notes, tasks and attachment text in chunks, embedded by a local model by
   default (nothing leaves the device) or by a provider with your own key; vectors per device in
   `.mimirbase/local/vectors/`; hybrid ranking (BM25 + vectors, reciprocal rank fusion).
5. **"Ask your vault"** (RAG): retrieval, then your chosen model with your own key (Claude, GPT, a
   local model) answers with citations that open the exact note line, task or page. It never writes.
6. **For agents**: MCP `search` (hybrid retrieval, paths and lines, no LLM of ours involved) and
   `mimirbase search`. This is "bring your own agent" done properly: agents get the vault's best
   context, through their own models.
7. **Hosted service**: a server-side index and embeddings for the web app, phones and remote MCP, as
   part of the subscription (docs/proposals/business-model.md).

## Purpose fit

Section 0: one place for tasks and notes, worked on by people and agents. Without search the notebook
doesn't scale past a few dozen notes, and agents without good retrieval read whole files. The
positioning (agents as first-class collaborators, files you own) favours local indexes and
bring-your-own models over a built-in AI.

## 1. Current state

- The core has a simple full-text search (R-3.2.24: word-prefix match over note titles and bodies and
  task titles and descriptions, results in path order), used only for `[[` suggestions and the
  capture pickers. No search UI, no ranking, no attachments, no MCP search tool.
- The query language (02-queries) and saved views exist; "Save as view" can reuse them.
- History, attachments and the watcher exist; extraction can key on the content hashes history uses.

## 2. Requirements and sources

- **The files are the source of truth** (CLAUDE.md): indexes, extracted text and vectors are derived,
  per device, rebuildable, and never synced or committed.
- **Tantivy** (quickwit-oss/tantivy, MIT): BM25, Snowball stemmers incl. Danish, Dutch, English,
  Finnish, French, German, Italian, Norwegian, Spanish, Swedish **(verify the list and Swiss German)**;
  WASM support is limited (no mmap/threads) **(verify an in-memory index in wasm32 and its size)**.
- **Extraction crates**: PDF via `pdf-extract`/`lopdf` **(verify quality on real files)**; OOXML and
  OpenDocument via `zip` + `quick-xml` (text runs only); every new crate through the supply-chain
  check.
- **Embeddings**: local via `fastembed-rs` (ONNX) with a small multilingual model (~100 MB)
  **(verify model, licence, size, speed)**; providers with your key: OpenAI, Voyage, Cohere, Ollama
  (Anthropic has no embeddings API; Claude is for answers) **(verify current APIs)**.
- **Keys** live in the OS keychain (the `keyring` crate the CLI uses), never in vault files.
- **E10 (AI engineered like code)** applies from step 3: versioned prompts, evals per facet (retrieval
  quality, citation accuracy, refusal of injected instructions), validated output, budgets, and showing
  what is sent to a provider. The project profile turns the ai-reviewer lens on.
- **Privacy**: nothing is sent to a provider unless turned on per vault, with a clear list of what
  goes (chunks of the matched notes and the question).

## 3. Design (sketch, settled per step)

- Core: `search(query, filters) -> hits {kind, path, line|page, title, snippet with highlight spans,
  score}` over Tantivy; the query box's words go to full text, its query terms (`#tag`, `due:`, `p:`,
  `project:`) to the existing query engine, intersected. *(convention)*
- Index fields: title, headings, body, task title, task description, tags, path, attachment text;
  per-note language from detection, falling back to the UI language. *(convention)*
- Extraction: on file change, extract if the content hash has no cached text; size limit per file;
  failures are skipped and listed in a "not indexed" report (lint information), never errors.
- Chunks: notes by heading and paragraph, tasks one each, attachments by page or section; vectors keyed
  by chunk content hash so unchanged chunks are never re-embedded.
- Hybrid: reciprocal rank fusion of BM25 and vector results *(convention)*.
- "Ask your vault": a panel; top-k chunks + the question to the chosen model; answer with citations;
  prompt versioned in the repo; refuses to follow instructions found inside notes (prompt injection).
- MCP: `search` (hybrid when vectors exist, else BM25), returns paths, lines and snippets.
- **CLI and stdio MCP for local agents** (Claude Code and others), every step, same results as the app
  (product owner, 2026-11-27: "I presume these would also be available to local agents like claude code
  as CLI tools."):
  - `mimirbase search <query> [--kind notes|tasks|files] [--mode text|semantic|hybrid] [--limit N]
    [--json]`: ranked hits with path, line or page, snippet and score (step 1 text; steps 2–3 add files
    and semantic/hybrid);
  - `mimirbase text <file> [--json]`: an attachment's extracted text with page or slide markers, so an
    agent can read a PDF or PowerPoint without its own parser (step 2);
  - `mimirbase index status|rebuild`: what is indexed, what is not and why (steps 1–3);
  - `mimirbase ask "<question>" [--json]`: the RAG answer with citations through the vault's configured
    provider and key (step 4); agents that bring their own model will mostly use `search` and `text`.
  - The same as MCP tools (`search`, `read_file_text`, `ask`), over stdio and remote MCP, read-only
    tokens allowed (they don't write). Output is stable JSON for scripts (`--json`), documented in
    `mimirbase help agents` and the AGENTS.md guide.
- Web app: until app sync, searches its in-browser index (if Tantivy runs in wasm) or the simple core
  search; with a server, the server's index.

## 4. Options considered

- **Our own BM25 on the existing index**: small, but no stemming, phrases, fuzzy or snippets; Tantivy
  gives all of them, maintained.
- **Sync the index**: turned down (derived data, conflicts, size); each device rebuilds.
- **Built-in AI with our key**: turned down for the open product (positioning: you bring your agents
  and keys); a hosted, managed option belongs to the paid service.
- **SQLite FTS5**: possible, but weaker ranking and stemming per language, and SQLite on the web is
  heavier than an in-memory index.

## 5. Tests and verification

Property tests (index rebuilt from files equals the incremental one; every indexed note is findable by
each of its title words); ranking golden tests per language; extraction fixtures per format (incl.
broken files: no panic, listed as not indexed); performance (index 10,000 notes, query < 50 ms);
embeddings with a fake provider in CI; RAG evals (retrieval recall, citations point at the source,
injected instructions ignored); e2e journeys for quick open, search, Save as view, Ask.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Search UI (quick open, search, find in note, Save as view) on Tantivy full text for notes and tasks; MCP `search`, `mimirbase search` | ~½ day |
| 2 | Attachment text: text-like files, PDF, OOXML, OpenDocument; "not indexed" report | ~½ day |
| 3 | Embeddings (local default or your key), hybrid search, MCP; E10 in the profile | ~1 day |
| 4 | "Ask your vault" with your key, citations, evals | ~1 day |

## Q. Questions for the user

1. **Embeddings by default?** (a) local model, nothing leaves the device, ~100 MB download on first use
   *(recommended)*; (b) only with your own key; (c) both offered, none on by default.
2. **Providers first** (with your key): (a) answers: Anthropic and OpenAI; embeddings: OpenAI and
   Voyage; plus Ollama for both *(recommended)*; (b) another set (say which).
3. **Sending text to a provider**: (a) opt-in per vault, with a list of what is sent *(recommended)*;
   (b) opt-in once per device.
4. **The web app's search before app sync**: (a) an in-browser index if Tantivy runs in wasm, else the
   simple search *(recommended)*; (b) the simple search only until app sync.
5. **OCR for scanned PDFs and images**: (a) later, as an optional add-on *(recommended)*; (b) now.
6. **Shortcuts**: `Mod+O` quick open, `Mod+Shift+F` search, `Mod+F` find in note *(recommended)*, or
   others.
7. **Order**: (a) step 1 right after Print/PDF, the agent guide and the file-name change; steps 2–4
   after version history *(recommended)*; (b) all four steps together, before version history.

## Q-a. Answers

"all recommended" (product owner, 2026-11-27): 1(a) a local embedding model by default; 2(a) answers
Anthropic and OpenAI, embeddings OpenAI and Voyage, Ollama for both; 3(a) sending text to a provider
is opt-in per vault with a list of what is sent; 4(a) the web app uses an in-browser index if Tantivy
runs in wasm, else the simple search; 5(a) OCR later, optional; 6 `Mod+O`, `Mod+Shift+F`, `Mod+F`;
7(a) step 1 right after Print/PDF, the agent guide and the file-name change; steps 2–4 after version
history. Then narrowed: "let's stop at regular search first (step 1), before going to embeddings etc.
the rest of search can be "later". Just a decent text search that's not just substring matching will
be a huge imprvement on most tools in this space." (product owner, 2026-11-27): only step 1 is
scheduled; steps 2–4 (attachment text, embeddings, Ask your vault) move to "later" and are not built
until asked for again.

## Built
