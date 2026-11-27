---
title: Attachments, embedded images and PDF previews
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [format, ux]
decisions: [2026-11-27-attachments-in-the-core-one-configurable-folder-the-file-s-o.md, 2026-11-27-attachments-in-the-app-inline-images-pdf-previews-with-pdf-j.md] # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Do our notes and tasks support file attachments, including embedded images and pdf previews?"
(product owner, 2026-11-27), then, asked whether to draft a proposal: "Yes" (product owner,
2026-11-27).

## Summary

- Add files to a note by pasting, dragging or picking them in the editor. The file is copied into
  the vault and a link to it goes in at the cursor (`![[…]]` for an embed).
- Show embedded images inline in the editor's live preview, at most the editor's width.
- Show an embedded PDF as a preview card: first page, file name, page count. Clicking it opens the
  whole PDF in an in-app viewer, which can hand it to the system viewer.
- Other files become a file card (icon, name, size) that opens the file in the system app.
- Tasks need no new syntax. Attachments in a task's line or its subtree show in the task's detail.
- The CLI and MCP gain "add an attachment" and "list attachments". MCP never returns file bytes
  in v1.
- Lint reports attachments no note links to, as information only. Renaming an attachment
  rewrites the links to it, as renaming a note does.
- All of this is built on what exists: the format already has embeds, and sync already moves files
  whole. The main new work is the app (rendering, adding files) and a PDF renderer.
- Effort: about 5 to 7 build days in 7 steps (§6). The first useful step, images, is about 1.5 days.

## Assumptions

None is built on yet. Every open point is a question in §Q, with a recommended answer.

## Purpose fit

Section 0's first success measure is that the product owner uses this daily as their only task
manager **and notebook** by the end of phase 3. A notebook that can't show a screenshot, a scanned
receipt or a PDF it links to falls short of that. Attachments stay plain files in the vault, so they
fit "the markdown files are the source of truth" and agents can read them directly. No non-goal is
touched. Obsidian compatibility is a non-goal, so `![[…]]` keeps our own meaning, and Obsidian's
size syntax (`![[x.png|300]]`) is not adopted unless §Q11 says so.

## 1. Current state

What exists:
- **Format.** The vault layout has an `attachments/` folder (docs/spec/01-vault-format.md:19), but
  `mimirbase init` doesn't create it (`INIT_FILES` in `crates/vault-core/src/vault/templates.rs`).
  Notes link to files with the embed `![[file.png]]`, with `[[file.pdf]]`, or with standard markdown
  `![alt](path)`. All of these are parsed and indexed, and images count as embeds (R-3.1.23 and
  R-3.1.24, docs/SPEC.md:186, :192). Links resolve by path, then by file name (R-3.2.22,
  docs/SPEC.md:487).
- **Files.** `Vault::read_bytes` (crates/vault-core/src/vault/mod.rs:342) and whole-content writes
  (:105) handle binary files.
- **Sync and history.** Files that aren't notes are merged whole. If two edits clash, the later one
  wins and the losing copy is kept as `name (conflict YYYY-MM-DD).ext` (R-3.4.15,
  docs/SPEC.md:812; docs/spec/04-sync.md:88). History and undo cover them.
- **Server.** Each uploaded blob may be at most `sync.max_blob_bytes`, 32 MiB by default; larger ones
  get 413 `payload_too_large` (docs/SPEC.md:1193, crates/mimirbased/src/config.rs:291). There is no
  per-vault quota.
- **Lint.** Links to files other than notes are checked only when it is given a file list
  (R-3.1.55, docs/SPEC.md:378).

What's missing:
- **Rendering.** The editor shows an embed as a styled link, not as the image or PDF
  (app/src/shell/editor/livePreview.ts:122).
- **Adding files.** There is no paste, drop or file picker, and no rule for where an added file goes
  or what it's called.
- **Image security policy.** The app's Content-Security-Policy allows images only from `'self'` and
  `data:` (app/src-tauri/tauri.conf.json:28, app/vite.config.ts:14). Showing vault files needs
  `blob:` as well.
- **Core API.** The session API (crates/vault-core/src/session/) can't add or list files, and can't
  return a file's bytes to the UI.
- **CLI and MCP.** They have no attachment commands. MCP's tools are `list_vaults`, `query_tasks`,
  `get_task`, `create_task`, `update_task`, `complete_task`, `move_task`, `read_note`,
  `append_to_note` and `get_backlinks`.
- **Tests.** Nothing tests large binary files end to end, from a device through the server to
  another device.

## 2. Requirements and sources

- **Image formats the app can show.** It shows what the platform web views decode: PNG, JPEG, GIF,
  WebP and SVG in WebKit (macOS, iOS, Linux WebKitGTK), WebView2 (Windows) and Android WebView. AVIF
  and HEIC support varies, and HEIC is the iPhone camera's default. **(verify)** per platform before
  step 2. A format the platform can't decode falls back to a file card.
- **SVG security.** An SVG shown through `<img>` runs no scripts and loads nothing external (HTML
  standard, "images" processing model; MDN "SVG as an image"). **(verify)** SVGs are therefore shown
  only through `<img>` from a `blob:` URL, and are never inlined into the page.
- **PDFs in web views.** No web view has a dependable built-in PDF viewer: WebKitGTK and Android
  WebView show none, and WebView2's depends on settings. **(verify)** A bundled renderer is needed
  for the same behaviour everywhere. pdf.js (Mozilla, Apache-2.0) is the standard one. **(verify)**
  its licence and its size (about 1 MB of worker script) against `cargo deny`/`npm audit`
  expectations and the app's weight budget.
- **PDFs are untrusted input.** pdf.js has had a script-execution advisory: CVE-2024-4367, fixed in
  4.2.67, with `isEvalSupported: false` as the mitigation. **(verify)** Use the latest version with
  evaluation turned off, and keep the worker under the existing CSP, with no `unsafe-eval`.
- **Portable names.** Added files follow the path rules for every platform (R-3.1.1,
  docs/spec/01-vault-format.md).
- **Upload size.** The server's 32 MiB per-blob limit already applies. The app should refuse
  anything larger when it is added, rather than fail later at sync.

## 3. Design

**Format** (vault-core; only vault-core writes vault files)
- *(convention)* An added file is written with a minimal write, and the inserted link is one new
  piece of text at the cursor. Nothing else in the note changes.
- Where the file goes (§Q1), how it's named (§Q2) and which link form goes in (§Q3) are rules in
  vault-core, configured in `config.toml` where §Q1 says so. They are not hard-coded in the UI.
- *(convention)* An added file that is byte-identical to an existing attachment reuses it: same
  SHA-256, no copy.
- Renaming an attachment rewrites the links to it through the note-rename machinery
  (docs/SPEC.md:338), if §Q8 agrees.
- Lint adds the information-level finding `unused-attachment` for a file in the attachments folder
  that nothing links to (§Q8). It is not a problem, so a vault with one is still lint-clean.

**Core API** (session; used by the desktop app through Tauri and by the web app through WASM)
- `add_attachment(note, file_name, bytes) -> { path, link }`.
- `read_file(path) -> bytes`, for files that aren't notes, with a size check.
- `list_attachments(note?)`, which lists files and the notes that link to them, using the index.
- *(convention)* The UI never builds file paths itself. It asks the core to resolve a link
  (`resolve_link` exists) and then reads the file's bytes.

**UI**
- Live preview: an embed whose target is an image becomes an `<img>` widget from a `blob:` URL,
  revoked when the widget goes away. Its alt text is the link text or the file name. The raw
  `![[…]]` text shows when the cursor is on the line, as other live-preview marks behave today.
- PDF embed: a card with the first page, the name and the page count, rendered lazily when it
  scrolls into view. Clicking it opens an in-app viewer (§Q5).
- Other files: a card with icon, name and size. Clicking it opens the file in the system app on
  desktop, through a Tauri opener command limited to files inside the vault. On the web, it
  downloads the file.
- Adding: paste or drop a file into the editor, or use a toolbar or command-palette "Attach file…".
  Pasted screenshots get a generated name (§Q2). A file over the size limit is refused with a
  message.
- Task detail: a list of the attachments linked from the task's line and its subtree (§Q6).
- Every new string (card labels, the size message, "Attach file…") is in all 12 catalogues,
  written for each market. Sizes and page counts use `Intl`.

**CLI and MCP** (§Q10)
- `mimirbase attach <file> --note <note>` copies the file in and appends the link.
- MCP `add_attachment` takes base64 content and has a lower size limit. MCP `list_attachments`
  returns paths, sizes and linking notes, but no bytes.
- Agents that edit files can put a file in `attachments/` and write the link themselves, as they
  can today. `AGENTS.md` (generated) gets one paragraph on this.

**Sync** (§Q9)
- Nothing changes on desktop: every file syncs. Downloading attachments only when needed on the web
  and on mobile is a sync-protocol change, sized in §Q9, and a separate step if chosen.

**Configuration**
- `attachments = "attachments"` in `config.toml` (the folder), if §Q1 picks a configurable folder.
- *(convention)* Nothing else is configurable in v1.

## 4. Options considered

`discipline decisions search attachment` and `search embed` found nothing decided on this before.

- **Attachments as base64 inside the markdown:** turned down. It makes notes unreadable for people
  and agents and very large to diff and merge, and it breaks minimal writes.
- **Attachments in a separate store, outside the vault files:** turned down. It breaks "the
  markdown files are the source of truth" and self-hosting from a folder.
- **The platform's built-in PDF viewer instead of pdf.js:** turned down for in-app previews,
  because it is missing on Linux and Android (§2). It is kept as "Open in system viewer".
- **A new `@attach(...)` task token:** offered as §Q6(b), but not recommended. A link in the task's
  text already does the job and needs no new syntax.
- **Obsidian-style size syntax `|300`:** not proposed (§Q11), because Obsidian compatibility is a
  non-goal.

## 5. Tests and verification

- vault-core: unit tests for naming, folder choice and link insertion, for each §Q answer.
  - A property test: adding any file name gives a portable, unique path, and the note's other lines
    are unchanged (minimal writes).
  - A property test: the reuse rule never links to a file with different bytes.
- Rename: a test that renaming an attachment rewrites every link form (wiki, embed, markdown,
  relative and absolute).
- Lint: tests for `unused-attachment`, and that it isn't counted as a problem.
- Sync: a real-server test (mimirbased in the test harness) that a 20 MiB file goes from device A to
  device B unchanged. A file over 32 MiB is refused when it is added, before any upload.
- App (Vitest): the image widget, the PDF card with a small fixture PDF, the file card, paste and
  drop handlers, the size message, and that each `blob:` URL is revoked.
- Security: a malicious-SVG fixture (script, external `href`) runs nothing and fetches nothing. A
  PDF fixture with JavaScript runs nothing. `unsafe-eval` stays out of the CSP, and a test pins the
  CSP strings.
- End to end (Playwright, desktop and web): paste an image, see it inline, reload, still there.
  Drop a PDF, see its first page, open the viewer.
- MCP and CLI: tool tests for `add_attachment` and `list_attachments`, including the size limit and
  read-only tokens.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | vault-core: add, read and list attachments, naming, folder, link insertion, config; spec and decision | 1 day |
| 2 | App: inline images in live preview, CSP `blob:`, file cards, open in system app (desktop) | 1 day |
| 3 | App: paste, drop and "Attach file…", size check, i18n in 12 locales | 0.5–1 day |
| 4 | PDF: pdf.js dependency (supply-chain review), preview card, in-app viewer, security fixtures | 1–1.5 days |
| 5 | Rename rewrites attachment links; lint `unused-attachment`; task detail list | 0.5–1 day |
| 6 | CLI `mimirbase attach`, MCP `add_attachment` and `list_attachments`, AGENTS.md paragraph | 0.5 day |
| 7 | Sync test with a large file; e2e journeys; review loop; gate | 0.5–1 day |
| (8) | Only if §Q9(b): download attachments only when needed on web and mobile (protocol change) | 2–3 days |

Steps 1 to 3 give working images. Step 4 adds PDFs.

## Q. Questions for the user

1. **Where does an added file go?** Options:
   - (a) one `attachments/` folder at the vault root, configurable in `config.toml` *(recommended:
     the layout already has it, it's easy for agents, and notes stay uncluttered)*;
   - (b) next to the note it's added to;
   - (c) a sub-folder per note (`attachments/<note name>/`).
2. **How is an added file named?** Options:
   - (a) its own name, with ` 2`, ` 3`, … added if that name is taken. A pasted image with no name
     becomes `Pasted image 2026-11-27 14.03.png`, localised *(recommended)*;
   - (b) always a generated name (date and time, or a short hash);
   - (c) ask each time.
3. **Which link goes into the note?** Options:
   - (a) the full path, `![[attachments/receipt.pdf]]` *(recommended: it never becomes ambiguous,
     and agents can read it directly)*;
   - (b) the file name only, `![[receipt.pdf]]`, which resolves by name;
   - (c) a standard markdown image or link, `![](attachments/receipt.pdf)`.
4. **Which files get a preview?** Options:
   - (a) images (PNG, JPEG, GIF, WebP, SVG, plus whatever else the platform decodes) and PDFs;
     everything else gets a file card *(recommended)*;
   - (b) also audio and video, with players;
   - (c) images only for now.
5. **How does a PDF preview look?** Options:
   - (a) a card with the first page; a click opens an in-app viewer that can hand the file to the
     system viewer *(recommended)*;
   - (b) the whole PDF inline, scrollable, inside the note;
   - (c) a file card only, which opens in the system viewer.
6. **How do tasks get attachments?** Options:
   - (a) no new syntax: a link in the task's line or under it counts, and the task's detail lists
     them *(recommended)*;
   - (b) a new `@attach(path)` token on the task line.
7. **Size limits?** Options:
   - (a) keep the server's 32 MiB per file and refuse larger files when they are added, with no
     per-vault quota until SaaS pricing (phase 4) *(recommended)*;
   - (b) a different per-file limit (say which);
   - (c) a per-vault quota now.
8. **Unused and renamed attachments?** Options:
   - (a) deleting a note never deletes its files; lint lists unused attachments as information;
     renaming a file rewrites its links *(recommended)*;
   - (b) deleting a note also deletes attachments nothing else links to (undoable through
     history);
   - (c) never rewrite links when a file is renamed.
9. **Do the web app and phone download every attachment?** Options:
   - (a) yes, every file syncs everywhere, as now *(recommended for now: no protocol change; revisit
     in phase 3, mobile)*;
   - (b) download attachments only when they are opened, and cache them (about 2–3 more days, a
     sync-protocol change).
10. **Agents and attachments?** Options:
    - (a) CLI `mimirbase attach`, MCP `add_attachment` (base64, limited to 5 MiB) and `list_attachments`;
      no file bytes back through MCP *(recommended)*;
    - (b) also let MCP return images to agents that can read them;
    - (c) no new tools: agents write files into the folder themselves.
11. **Image size in a note?** Options:
    - (a) no size syntax: images show at their natural size, at most the editor's width
      *(recommended)*;
    - (b) a size syntax (for example `![[x.png|300]]`).
12. **When?** Options:
    - (a) after your answers to the open review questions and build assumptions, before phase 3
      *(recommended)*;
    - (b) now, ahead of those answers;
    - (c) in phase 3, with mobile.

## Q-a. Answers

"I have responded to all the open questions, all recommended here too." (product owner, 2026-11-27)

Every question takes its recommended answer: 1(a) one `attachments/` folder, configurable; 2(a) the
file's own name, pasted images dated; 3(a) the full path; 4(a) images and PDFs, file cards for the
rest; 5(a) a first-page card and an in-app viewer; 6(a) no new task syntax; 7(a) 32 MiB per file, no
quota until SaaS; 8(a) files outlive notes, lint lists unused ones, renames rewrite links; 9(a) every
file syncs everywhere for now; 10(a) CLI and MCP add and list, no bytes back; 11(a) no size syntax;
12(a) built after the answers to the review questions and build assumptions, before phase 3.

## Built

### Core (steps 1, 5, 6 and 7)

Rules R-3.1.59, R-3.3.4, R-3.3.49, R-3.3.68, R-3.10.3, R-3.10.10 to R-3.10.13; docs/spec/01-vault-format.md
"Attachments", docs/spec/03-agents-mcp-cli.md; decision
docs/decisions/2026-11-27-attachments-in-the-core-one-configurable-folder-the-file-s-o.md. Code in
`crates/vault-core/src/session/attach.rs`, `crates/vault-core/src/paths/portable.rs`,
`ops::rename_file_links`, `lint::lint_vault`, `app/src-tauri/src/attach.rs`, the `vault-wasm`
bindings, `mimirbase attach`/`mimirbase attachments`, and the MCP tools. Conventions taken (the user-visible
ones are marked assumed in the spec):
- Links resolve to files only when no note matches, by path or by the full file name (never the
  stem), through the one resolver (`ops::FileTable`); lint checks file links the same way.
- Names lose what would break a wiki link (`# [ ] ^`, backticks, white space at the ends); a name
  the parser would still misread (emphasis markers) gets the plain form; an empty name is
  `attachment`; a Windows device name gets `_`.
- Reuse compares bytes, under the attachments folder only.
- `LinkTarget` gained `{ file }`; `ApiError` an optional `field`.
- Tauri bytes cross raw (request body plus percent-encoded headers; `ArrayBuffer` back); the opener
  is the `open` crate (not tauri-plugin-opener, 34 more crates), refusing programs and scripts.
- MCP's 5 MiB is checked on the base64 length before decoding.
- Renaming an attachment is an operation only; no client offers renames yet (notes neither).
- The web client's write-ahead copy covers notes only, so the web UI adds a file through
  `VaultClient.write`, which flushes it to the browser storage before the link is inserted.


### App (steps 2, 3, 4 and the UI of 5)

Rules R-3.6.36 to R-3.6.40; docs/spec/06-ux.md "Attachments"; code in `app/src/shell/attachments/`.
Conventions taken (the user-visible ones are marked assumed in the spec):
- pdf.js is `pdfjs-dist` 6.5.438 (Apache-2.0). Its `isEvalSupported` option no longer exists: pdf.js 6
  dropped the eval-based glyph compiler, so tests pin that its bundles contain no `eval` or
  `new Function` and that the release is past the CVE-2024-4367 fix. WebAssembly decoders are off
  (their JavaScript fallbacks run), so the desktop policy needs no `wasm-unsafe-eval`. The worker,
  the fallbacks and the standard fonts are served by the app under `pdfjs/`; CMaps are not bundled.
- Pages are drawn to a canvas only, with no annotation, form or text layer.
- Sizes use steps of 1,024 with kB/MB/GB; the limit reads "32 MB".
- A pasted file gets the dated name when it has no name or the browser's `image.<ext>`; the date
  and time come from `Intl` in the UI's locale with path-unsafe characters replaced.
- Several added files go in one link per line at the cursor.
- In the task panel, a PDF opens in the viewer and every other file (images too) as a file card does.
- A Ctrl/Cmd-click on a plain link to a file (`[[x.pdf]]`) opens it like its card.

