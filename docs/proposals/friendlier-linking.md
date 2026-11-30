---
title: Friendlier linking — links as chips, a preview, and linking without syntax
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-29
area: [ux]
decisions: []                # the docs/decisions/ files this proposal leads to (step 0)
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call; the product owner accepted every recommended answer
> ("Linking proposal: as recommended.", 2026-11-29), so they count as answered (§Q-a). Statements
> about laws, standards or third-party behaviour cite a source; those marked **(verify)** must be
> checked against the primary source before the step that implements them. The spec and
> `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"I feel like the linking in the app, both notes and todos, is a bit clunky, especially for non
markdown experts. Is there any way of making it a bit nicer?" (product owner, 2026-11-29)

After the ideas in this proposal: "Linking proposal: as recommended." (product owner, 2026-11-29)

## Summary

- **The markdown does not change.** `[[Note]]`, `[[Note|text]]`, `[[Note#Heading]]`, `[[@t-8f2k]]`
  and `[text](https://…)` stay exactly as R-3.1.23/R-3.1.24 define them. Only how the app shows and
  inserts links changes, so agents, the CLI, MCP and the agent guide are unaffected.
- **Links become chips** off the cursor: a note chip (note icon and the note's title or the link's
  text), a task chip (a read-only checkbox, the title, and live state: done, cancelled, blocked,
  status, held by). The syntax unfolds only for the link the cursor is in.
- **Hover or focus shows a preview card:** a note's first lines, a task's details, a web address's
  host (never fetched). Opening stays as today (Ctrl/Cmd+click in the editor, a click in a task
  title), plus an "Open" button on the card and Mod+Enter on the link at the cursor.
- **Linking without syntax:** Mod+K and the toolbar's Link button open one picker (notes, headings,
  tasks and projects by title, through the one search field's ranking) instead of writing
  `[text]()`; the selected text stays as the link's text; "Create note “…”" when nothing matches;
  a typed web address still makes a web link.
- **A "/" menu** at a line's start or after a space (Link, Task link, the toolbar's actions, Table,
  Date), never in code, frontmatter, links or mid-word.
- **"Copy link"** in every note and task menu (plain `[[…]]` text, so it pastes as a link anywhere),
  and **dragging** a note or task from the tree or a task list into a note links it.
- **Task titles get the same:** chips in titles, `[[` suggestions and Mod+K while editing a title.
- **The core writes the link text and checks it resolves** (one implementation of the format): a
  new pure `format_link`, a `link_target` that always resolves back to the chosen note (today's `[[`
  suggestions write the title, which can resolve to another note of the same title), `ensure_id`
  for tasks that have no id yet, and one batched `link_states` per parse for the chips.
- **Effort:** about 7.5 h of agent time in 8 steps, verification included. **Queue:** right after
  agents in the app, before LikeC4 (§6).

## Assumptions

Every point the request, the spec and the decisions left open is a question in §Q with a recommended
answer; the product owner took all the recommendations, so none is still an assumption. The one
point this proposal inherits unsettled is R-3.1.69's "`[[Note\|text]]` in a cell is no link"
(assumed 2026-11-29, not confirmed; listed in `.agents/work/main.md`); §Q11 works around it without
changing the format.

## Purpose fit

Section 0 of docs/SPEC.md: one place for tasks and notes, linked, usable by people who are not
markdown experts and by agents editing the same files. Links are what make it a "linked notebook";
today a person has to know `[[`, `[[@`, `|` and that Ctrl/Cmd+click opens, and a task link reads as
a bare id. This moves the "people use it daily" success measure without touching the plain-files
promise: nothing new lives outside the markdown, and nothing changes for agents. No non-goal is
touched (no rich-text storage, no proprietary format).

## 1. Current state

What exists (file references are the tree on 2026-11-29):

- **Live preview of links.** `buildSpecs` (app/src/shell/editor/specs.ts:162) marks every link as
  `cm-link` and hides the brackets and target only for a wiki link *with text*
  (`[[Note|text]]` → "text", R-3.6.19, R-3.1.23). A plain `[[Note]]` shows its brackets off the
  cursor's line, and `[[@t-8f2k]]` shows `[[@t-8f2k]]`: a person sees an id, not the task. The
  cursor's whole line shows raw syntax (R-3.6.19, R-3.6.53); widgets for embeds, tables and diagrams
  are in app/src/shell/editor/livePreview.ts.
- **Opening.** Ctrl/Cmd+click on a link opens it (`openInEditor`,
  app/src/shell/editor/NoteEditor.tsx:413; shared resolution in app/src/shell/openLink.ts,
  `useOpenResolvedLink`): a note in the editor, a task link the task's note at its line
  (docs/decisions/2026-11-27-ctrl-click-on-a-task-link-opens-its-note-at-the-task-s-line.md), a web
  address in the browser, a missing target says "“X” isn't in this vault"
  (docs/decisions/2026-11-28-afternoon-answers-editor-missing-links-vault-restore-verification-pairs.md).
  A plain click places the cursor. Links inside drawn table cells open the same way
  (livePreview.ts `linkOf`, R-3.6.65). There is no keyboard way to open a link in the editor and no
  preview.
- **Inserting.** `[[` and `[[@` autocomplete from `core.suggest`
  (NoteEditor.tsx:505, app/src/shell/linkContext.ts, R-3.6.21); the Outcome field reuses
  `linkContext` (app/src/shell/tasks/Outcome.tsx). The core's `Session::suggest`
  (crates/vault-core/src/session/mod.rs:791) inserts a note's **title**, a heading as
  `Title#Heading`, and a task's `@id`, and **skips tasks without an `@id`** (mod.rs:823), so a task
  that was never touched by an op cannot be linked from the editor. Because links resolve by path,
  then file name, then title, first in path order (R-3.1.49), a title two notes share resolves to the
  first, so picking the second note writes a link to the first **(verify in step 1)**.
- **The Link button and Mod+K** (app/src/shell/editor/FormatToolbar.tsx:69, `toggleLink` in
  app/src/shell/editor/formatting.ts:271) write `[selected]()` with the cursor where the address
  goes, or unlink. Mod+K in a note's text makes a link instead of opening the one field (R-3.6.3,
  R-3.6.50; confirmed by the product owner in
  docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md; the
  one field kept it, docs/decisions/2026-11-29-one-search-field-for-search-quick-open-and-commands-the-note.md).
- **Task titles.** `TitleText` (app/src/shell/tasks/TitleText.tsx:23) shows a link as its
  **target** without brackets (a task link as its id, a `|text` ignored); a click opens it, the rest
  of the title edits (R-3.6.13, docs/decisions/2026-11-28-links-in-a-task-title-open-on-a-click-the-rest-of-the-title-.md;
  app/src/shell/tasks/titleLinks.ts). Mod+Enter opens the first link (R-3.6.14). The in-place title
  editor has no `[[` suggestions.
- **Task ids.** `@id` is added lazily by any op that touches a task (R-3.1.42); `add_blocker` gives
  the blocker an id when it has none (R-3.10.29). `ops::task::ensure_id`
  (crates/vault-core/src/ops/task.rs:111) exists but is not an `Op` the app can send
  (app/src/core/types.ts `Op`).
- **The one search field** (app/src/shell/search/SearchOrCommand.tsx, R-3.6.54) ranks notes by title
  and path (`core.search`, `titles: true`, at most 10) and open tasks (at most 5); projects are their
  `index.md` notes.
- **Drag.** The notes tree drags `application/x-vault-note` with the path
  (app/src/shell/notes/NotesTree.tsx:675, to move notes); task lists drag
  `application/x-vault-task` (app/src/shell/tasks/TaskList.tsx:506, to reorder/reschedule). The
  editor's drop handler takes only files (NoteEditor.tsx:552).
- **Menus.** Task rows have `RowMenu` (app/src/shell/tasks/RowMenu.tsx); the tree has its row menu
  (NotesTree.tsx). Neither offers "Copy link".
- **Print** (R-3.6.52): a link prints as its text followed by its target in brackets
  (app/src/shell/print/PrintViews.tsx:169, `.print-link-target`).
- **Tables:** links in cells draw as links (R-3.6.65); a pipe splits a cell even inside a wiki link,
  and `[[Note\|text]]` in a cell is no link (R-3.1.69, assumed 2026-11-29).
- **Agents** read and write the same syntax (docs/spec/03-agents-mcp-cli.md, the generated guide,
  docs/decisions/2026-11-27-agents-md-keeps-a-managed-block-and-the-full-guide-is-genera.md). Nothing
  here changes it.

Earlier decisions found with `discipline decisions search link` that bound this design: one
resolver (2026-11-27-one-link-resolver-matching-paths-ignoring-case), link text after the bar and
Mod+K in text (2026-11-27-review-answers-…-link-text-after), Ctrl/Cmd+click on a task link
(2026-11-27-ctrl-click-…), title links open on a click (2026-11-28-links-in-a-task-title-…), web
links through the shell (2026-11-28-web-links-in-task-titles-…), missing links say so
(2026-11-28-afternoon-answers-…), renames keep links (2026-11-27-a-rename-keeps-every-link-…). None
turned down chips, a preview, a picker or a slash menu.

## 2. Requirements and sources

- WAI-ARIA Authoring Practices: combobox with listbox popup (the picker, the "/" menu, as the one
  field already is) and the tooltip pattern (the preview card: shown on hover and focus, dismissed
  with Escape, not taking focus) — https://www.w3.org/WAI/ARIA/apg/patterns/combobox/ and
  https://www.w3.org/WAI/ARIA/apg/patterns/tooltip/ **(verify)**.
- WCAG 2.2 SC 1.4.13 Content on Hover or Focus (dismissible, hoverable, persistent), SC 1.4.3
  contrast 4.5:1, SC 2.1.1 keyboard, SC 4.1.2 name, role, value —
  https://www.w3.org/TR/WCAG22/ **(verify)**.
- CodeMirror 6: `Decoration.replace` widgets, `EditorView.atomicRanges`, `hoverTooltip`, and
  decorations drawn for the viewport only — https://codemirror.net/docs/ref/ **(verify)**.
- HTML drag and drop `dataTransfer` types and `dropEffect "link"` —
  https://html.spec.whatwg.org/multipage/dnd.html **(verify)**.
- Shortcut conflicts checked: Mod+L (browsers' address bar), Mod+Shift+K (Firefox's console) are
  taken in web browsers, which is one reason not to add a new link shortcut (§Q5).

## 3. Design

### 3.1 The core (vault-core; the only code that writes link syntax)

*(convention)* The UI never assembles `[[…]]` itself; it asks the core, so escaping and the table
rule live in one place (CLAUDE.md "One implementation of the format").

- `format_link(target: LinkTarget, text: Option<&str>, in_table_cell: bool) -> Result<String>`
  (pure, exposed like `parseNote`): `[[T]]`, `[[T|text]]` when the text differs from what the chip
  would show anyway, `[[@id]]`/`[[@id|text]]`, `[[T#Heading]]`, `[text](https://…)` for a web
  address. Text containing `[`, `]` or a line break is refused (`invalid`, field `text`): a link's
  inner text cannot hold them (R-3.1.23). In a table cell a text is never written (§Q11).
- `link_target(vault, note) -> String`: what to write inside `[[…]]` so the link resolves back to
  that note through R-3.1.49: the title when the title resolves to it, else the file name without
  `.md` when that resolves to it, else the path without `.md`. `suggest`, the picker, "Copy link"
  and drag use it, so a picked link always points at the picked note.
- `Op::EnsureId { task }` in the session's `Op` (the existing `ops::task::ensure_id`): one line-local
  write with the app as the actor, recorded in history; `suggest` and the picker list tasks without
  an id too, carrying their `TaskRef`, and the id is assigned when one is chosen (as `add_blocker`
  does for a blocker).
- `link_states(vault, from, links: &[LinkRef]) -> Vec<LinkState>`: one batched call per parse:
  for a note, its resolved path and title (and heading found or not); for a task, its title,
  status, `status_name`, blocked (R-3.10.29), the claim holder (R-3.10.30) and its note; for a
  file, its kind; for anything unresolved, `missing`. Index lookups only, no file reads.
- `link_preview(vault, from, link) -> LinkPreview`, on hover or focus only: a note's first lines as
  plain text parts (at most 5 lines or 300 characters of body after its title, markup as the core
  parsed it, embeds named not drawn); a task's detail as `getTask` gives it.

### 3.2 Chips in the note editor

- `buildSpecs` emits a `link` spec per wiki link and per markdown link to a note, task or web
  address (embeds stay as R-3.6.36 draws them). livePreview.ts draws it off the cursor as a
  `Decoration.replace` widget, made atomic so the cursor steps over it as one character until it
  enters (§Q2: the syntax unfolds for the link the cursor is inside or at either edge of, not the
  whole line).
- **Note chip:** note icon + the link's text, else the note's title (`Title › Heading` for a heading
  link) (§Q3). **Task chip:** a read-only checkbox showing open/done/cancelled, the text or the
  task's title, and small state marks: "Blocked", the status name, "Held by <name>" (§Q4). **Web
  chip:** a globe icon and the text (§Q14). **Missing:** the target as written, a dashed outline and
  a warning icon; its name says "“X” isn't in this vault".
- Chips take a max width (about 40 characters) and ellipsize; the full name is in the accessible name
  and the preview. Colours come from theme tokens, 4.5:1 in both themes.
- Drawn table cells (R-3.6.65) use the same chip parts through `inlineParts.ts`, so a cell's link is
  a chip too.
- Source mode shows the raw text as today.

### 3.3 The preview card

- Shown after a 400 ms hover on a chip *(convention)*, or when the cursor rests inside or beside a
  link for the same time, and on focus of a title link in the detail panel. It stays while the
  pointer is over it, Escape closes it, it never takes focus (WCAG 1.4.13).
- Note: the title, its folder, the first lines (§3.1), "Open". Task: checkbox state, title, due,
  priority, status, assignees, "Blocked by …", the note it is in, "Open" (its details) and "Open
  note". Web: the address and "Open in browser"; nothing is fetched (as remote images,
  R-3.6.36).
- Opening is unchanged (§Q1): Ctrl/Cmd+click opens; the card's "Open" opens without a modifier;
  **Mod+Enter in the editor opens the link at the cursor** (the task lists' Mod+Enter opens a
  title's first link, R-3.6.14) — the step checks Mod+Enter is free in the editor's keymap.

### 3.4 Linking without syntax: one picker

- **Mod+K and the Link button** (§Q5) open "Link to…": a combobox over a listbox at the selection,
  rows in labelled groups: Notes (ranked by title and path as the one field ranks them, at most 8),
  Projects (their index notes, by title), Headings (when the text has a `#`: `Note#Head`), Tasks
  (open first, then done and cancelled, at most 5; §Q10). The rows reuse `core.search` with the
  one field's parameters, so there is one ranking *(convention)*.
- The selected text becomes the link's text (`[[Target|selected]]`), unless it already equals what
  the chip shows (`[[Target]]`). With no selection, the link goes in at the cursor and shows the
  title. A selection with `[`, `]` or a line break disables the picker's insert and says why (the
  core's `invalid`).
- **"Create note “…”"** is the last row when the typed text matches no note exactly: `create_note` in
  the folder of the note being edited (§Q9), then the link to it, one undo step for the text.
- **A web address** typed in the picker (`http`/`https`) offers "Link to <address>", writing
  `[selected](address)`; this keeps what Mod+K did for web links.
- **In a link already:** Mod+K or the button on a link offers "Change link…" (the picker, keeping the
  text) and "Remove link" (today's `toggleLink` unlink, keeping the text).
- `[[` and `[[@` keep working as typed today, through the same rows and `link_target`.

### 3.5 The "/" menu

- Opens when "/" is typed at a line's start (after indentation, a list marker, a quote marker or a
  task box) or after a space or tab, and never in a code block, inline code, frontmatter, a link, a
  URL or mid-word (`and/or`, `1/2`) (§Q6). The "/" is written as typed; picking an item replaces it
  (the "/" and the filter typed after it) with the item's edit. Escape, a space, Backspace past
  the "/" or a filter matching nothing closes the menu and leaves the text as typed. So prose with
  "/" always types as before.
- Items (§Q7), each an existing action so there is one implementation: Link… (the picker), Link to
  a task… (the picker on Tasks), Task, Heading 1–3, Bulleted list, Numbered list, Quote, Code block,
  Diagram (a Mermaid fence), Table (R-3.6.66), Date (§Q8).
- Filtered by words, ignoring case and accents, against the item's name and per-locale keywords
  from the catalogues (`slash.table.keywords`: "table, grid" in en, "Tabelle, Raster" in de-DE), so
  no locale branches (CLAUDE.md, E4).

### 3.6 Copy link and drag to link

- "Copy link" in the tree's note menu, the note page's menu, the task row menu, the detail panel
  and the preview card. It copies plain text `[[<link_target>]]` or `[[@id]]` (giving the task an
  id first through `EnsureId`) and says "Link copied" (§Q15). Pasting it into a note or title is an
  ordinary text paste the core parses as a link: no paste code.
- Dragging a note from the tree or a task from a task list (their existing drag types) onto the
  editor puts the link at the drop point (`posAtCoords`, as files are dropped today); the editor's
  drop sets `dropEffect "link"`, so the tree's own drop (move) is unchanged *(convention)*.
  Dropping never moves anything (§Q16).

### 3.7 Task titles

- `TitleText` shows a link as a chip with the same parts as the editor (text, else title; task
  state), from the core's `title_marks` plus `link_states` batched per list (one call per list
  render, not per row). A click on a chip still opens it (R-3.6.13); a hover shows the card. In
  rows the chips keep `tabIndex -1` (the row's keys, Mod+Enter); in the detail panel they are
  focusable and show the card on focus.
- While a title is edited: `[[` and `[[@` suggest as in the Outcome field (reusing its combobox,
  app/src/shell/tasks/Outcome.tsx), and Mod+K opens the picker at the selection (§Q13).

### 3.8 Print

Chips print as their text: a note or task link without its target in brackets, a task link with a
checkbox glyph for its state; a web link keeps its address in brackets, as print does today (§Q12;
R-3.6.52, PrintViews.tsx:169).

### 3.9 Accessibility

- A chip in the editor is a `role="link"` element whose accessible name is the kind and the shown
  text and state: "Note: Q3 plan", "Task: Send invoice, done, blocked", "Missing link: “Foo” isn't
  in this vault". The text a screen reader reads in the editor's line is that name, not the syntax.
- The keyboard reaches every link without a pointer: the cursor stepping into a link unfolds it and
  shows the card after the pause; Mod+Enter opens it; Escape closes the card.
- The picker and the "/" menu are combobox + listbox, as the one field is (`aria-activedescendant`,
  Up/Down, Enter, Escape), each group labelled.
- `prefers-reduced-motion`: the card appears without animation.

### 3.10 The 12 locales

New strings (about 35: the picker's rows and groups, "Create note “{title}”", "Link to {address}",
"Change link…", "Remove link", "Copy link", "Link copied", chip state marks, the card's labels, the
"/" items with their keywords, the accessible names, the refused-text message). Each is written for
its market (en-US, en-GB, de-DE, de-CH without ß, fr, it, es, nl, sv, da, nb, fi), in the
established register and terms (SPEC section 5): for example "Verknüpfen mit …"/"Notiz „…“
anlegen" (de), "Lier à…"/"Créer la note « … »" (fr) — final wording by the step's native pass,
not copied from here. The i18n completeness check covers the new keys.

### 3.11 Performance

- One `link_states` call per parse (the editor already reparses per edit, R-3.6.49), sent only when
  the set of link targets changed since the last call, so typing prose sends none *(convention)*.
  The answers are kept per target and dropped when the vault's revision changes (as the one field
  uses `revision`), so a task completed elsewhere updates its chips.
- Task lists send one `link_states` per list for all titles' links, not one per row.
- Widgets are drawn for the viewport only (CodeMirror), and a chip widget compares equal when its
  shown parts are the same, so a reparse redraws only changed chips.
- Budget: a 2,000-link note: `link_states` under 20 ms in the core, the editor's update under
  16 ms per keystroke; a test pins the call count, a benchmark pins the core time **(verify the
  numbers in step 2)**.
- The card's `link_preview` runs on hover/focus only and is cached per target until the revision
  changes.

## 4. Options considered

- **Chips vs keeping marked text with hidden brackets.** Hidden brackets alone (as for `[[Note|t]]`)
  would still show a task's id and no state. Chips chosen.
- **Per-link vs per-line syntax reveal** (§Q2): per-line matches the other markup (R-3.6.53) but
  makes a line with several links jump while typing next to one. Per-link chosen for links only.
- **Plain click opens vs Ctrl/Cmd+click** (§Q1): plain-click-opens (as some editors do) makes placing
  the cursor in a link need arrows or a click beside it, and reverses a confirmed behaviour
  (R-3.6.19). Kept as today; the card's "Open" gives a modifier-free way.
- **A new shortcut vs Mod+K** (§Q5): Mod+K in note text is already the link key, confirmed twice;
  free alternatives collide in browsers (Mod+L, Mod+Shift+K). Mod+K kept; only what it does
  changes (a picker instead of `[text]()`).
- **The UI assembling `[[…]]` vs the core** (`format_link`): the UI already writes `**` and
  `[text]()` itself, but link text has escaping and table rules; one core function keeps one
  implementation.
- **Rich storage** (links stored by id, or HTML in the clipboard): turned down; the files stay plain
  markdown (section 0, the source-of-truth rule) and pasting plain text is enough.
- **"/" anywhere vs at a line start only vs line start or after a space** (§Q6): anywhere breaks
  `and/or` and paths; line start only misses mid-sentence links. Line start or after a space chosen,
  closing on anything that doesn't match.
- **Checkbox in a task chip that completes the task** (§Q4): turned down for now; completing a task
  written in another note from a passing click is easy to do by accident.

## 5. Tests and verification

- **Core unit tests:** `format_link` for each kind, text equal to the title, `|` in text, refused
  `[`/`]`/line breaks, table cells; `link_target` for title, file name and path cases, duplicate
  titles, case and NFC; `EnsureId` adds an id once, never overwrites (R-3.1.42), records the actor;
  `suggest` lists an id-less task; `link_states` for every state (done, cancelled, blocked, status,
  claimed, missing, heading missing).
- **Core properties (proptest):** for any vault and any note in it, `[[link_target(n)]]` resolves to
  `n` (R-3.1.49); for any target and any text without brackets or line breaks, inserting
  `format_link(…)` into any note parses to exactly one new link with that target and text, and the
  rest of the note is byte-for-byte unchanged; parsing then writing the result changes nothing
  (round trip).
- **App unit (vitest), with fast-check:** the picker's insertion through the editor produces exactly
  the core's string at the selection and nothing else (a property over selections and targets);
  the "/" trigger opens only in the allowed contexts and every prose string containing "/" types
  unchanged when the menu is dismissed (property); chip specs for each kind; per-link unfold;
  atomic cursor movement; `link_states` called once per changed link set (call count); title
  chips; print parts; the drop handler for note and task drag types; "Copy link" text and the
  `EnsureId` op; the accessible names; no error logs (the test helper).
- **i18n:** completeness for all 12 locales; the slash keywords filter ignoring accents.
- **E2e journeys (Playwright, desktop and web):** select text → Mod+K → pick a note → the text shows
  as a chip and the file holds `[[Note|text]]`; pick "Create note “X”" → the note exists in the
  folder and the link opens it; type "/table" at a line start → a table; type "and/or" → stays text;
  a task link chip turns "done" when the task is completed in another tab; hover and keyboard
  preview, Mod+Enter opens; drag a note from the tree into the editor; "Copy link" on a task and
  paste into another note; a title edited with `[[` suggestions.
- **Verification:** screenshots of chips and the card in both themes and at phone width; the review
  loop on the touched units; `make check` by the main session.

## 6. Build steps

Place in the queue: **right after agents in the app (test build 3c), before LikeC4** (product owner,
2026-11-29).

| # | Step | Estimate |
|---|---|---|
| 0 | Decisions (the §Q answers; the queue place), spec edits (R-3.6.13, R-3.6.14, R-3.6.19, R-3.6.21, R-3.6.50, R-3.6.52, R-3.6.53, R-3.6.65 notes; 06-ux "Notes"), STATUS and the work file; verify the §2 sources | 0.5 h |
| 1 | Core: `format_link`, `link_target` (and `suggest` using it; confirm and regression-test the duplicate-title link), `Op::EnsureId`, id-less tasks in `suggest`, `link_states`, `link_preview`; both bridges and CoreApi; unit and property tests | 1.5 h |
| 2 | Editor chips: link specs, widgets, per-link unfold with atomic ranges, batched states with the revision cache, table cells, accessible names, print parts; tests incl. the call-count and perf checks | 1.5 h |
| 3 | Preview card (editor, task titles, detail panel) and Mod+Enter at the cursor; tests | 0.75 h |
| 4 | The picker for Mod+K and the Link button (groups, create note, web address, change/remove), `[[` and Mod+K in task title editing, title chips; tests incl. the insertion property | 1.25 h |
| 5 | The "/" menu (trigger rules, items, per-locale keywords); tests incl. the prose property | 0.75 h |
| 6 | "Copy link" in every note and task menu; drag from the tree and task lists into the editor; tests | 0.5 h |
| 7 | The 12 catalogues written natively; e2e journeys on desktop and web; screenshots; the review loop on the touched units; README claims | 0.75 h |
|   | **Total** | **7.5 h** |

## Q. Questions for the user

All answered "as recommended" (§Q-a).

1. **A plain click on a link chip in the editor.** Options: (a) as today: Ctrl/Cmd+click opens, a
   plain click places the cursor and unfolds the link; the preview card's "Open" and Mod+Enter open
   without a modifier *(recommended)*; (b) a plain click opens, editing by arrows or a click beside.
2. **Where the syntax shows.** (a) Only for the link the cursor is inside or beside; the rest of the
   line keeps its chips *(recommended)*; (b) the whole cursor line, as other markup.
3. **A chip's text when the link has none.** (a) The linked note's title (`Title › Heading` for a
   heading, the task's title for a task link), the target as written when it is missing
   *(recommended)*; (b) the target as written.
4. **The checkbox in a task chip.** (a) Shows the state only; the task is completed where it lives
   *(recommended)*; (b) a click completes or reopens the linked task.
5. **The shortcut.** (a) Keep Mod+K in a note's text (and the Link button), now opening the picker
   instead of writing `[text]()`; a web address typed there still makes a web link
   *(recommended)*; (b) a new shortcut and Mod+K unchanged.
6. **When "/" opens the menu.** (a) At a line's start (after indentation or a list, quote or task
   marker) or after a space, never in code, frontmatter, links, URLs or mid-word; anything that
   doesn't match closes it and leaves the "/" as typed *(recommended)*; (b) line start only;
   (c) anywhere.
7. **The "/" items.** (a) Link, Link to a task, Task, Heading 1–3, Bulleted list, Numbered list,
   Quote, Code block, Diagram, Table, Date, each an existing action *(recommended)*; (b) links only.
8. **What /date writes.** (a) On a task line it sets the task's due date through the date picker
   (as the due chip does); elsewhere it writes the picked date as `YYYY-MM-DD` text (portable,
   readable by agents) *(recommended)*; (b) the date in the locale's format as text.
9. **Where "Create note “…”" creates the note.** (a) In the folder of the note being edited; from a
   task title, the folder of the task's note *(recommended)*; (b) the vault root; (c) ask each time.
10. **Tasks in the picker.** (a) Open tasks first, then done and cancelled; a task without an id
    gets one when picked (one line-local write, in history) *(recommended)*; (b) open tasks with an
    id only, as today's `[[@`.
11. **A link with text in a table cell** (`[[Note\|text]]` is no link, R-3.1.69 assumed). (a) In a
    cell the picker writes `[[Target]]` in place of the selection, its chip showing the note's
    title, and says a cell's link can't carry its own text *(recommended)*; (b) settle the R-3.1.69
    assumption first so `\|` works in cells (a format change, outside this proposal).
12. **Print.** (a) Chips print as their text: note and task links without the target in brackets,
    a task link with a checkbox glyph; web links keep their address in brackets *(recommended)*;
    (b) as today: text, then the target in brackets.
13. **Task titles while editing.** (a) `[[` suggests and Mod+K opens the picker, as in a note's text
    *(recommended)*; (b) suggestions only.
14. **Web links.** (a) Chips with a globe icon; the card shows the address, nothing is fetched
    *(recommended)*; (b) marked text as today.
15. **What "Copy link" copies.** (a) Plain text `[[…]]` / `[[@id]]`, so it pastes as a link in any
    note or title and as markdown elsewhere *(recommended)*; (b) also a rich HTML link.
16. **Dragging into the editor.** (a) A note or task dropped on a note's text is linked there;
    nothing moves *(recommended)*; (b) no drag to link.
17. **Queue place.** (a) Right after agents in the app, before LikeC4 *(recommended; given)*.

## Q-a. Answers

"Linking proposal: as recommended." (product owner, 2026-11-29): every recommended answer in §Q, 1
to 17, is accepted.

## Built

- **Steps 0–1** (2026-11-30): the decision (2026-11-30-linking-is-made-friendlier-…) and the spec
  (R-3.10.38, R-3.6.96 to R-3.6.100; R-3.6.19, R-3.6.21, R-3.6.50, R-3.6.52 amended). The core in
  `crates/vault-core/src/session/links.rs`: `link_for` builds a link and checks it by parsing and
  resolving it (so a written link never points elsewhere: a property test), `link_target` (title,
  else file name, else path), `link_states` (2,000 links within budget), `link_preview`;
  `Op::EnsureId`; `suggest` writes through `link_target` (the duplicate-title regression) and offers
  tasks without an id with their address. Both bridges; `insertFor` in the app gives a picked task
  its id before linking (the editor's `[[@`, the Give dialog). *(convention)* The pure
  `format_link` became `link_for` in the session: checking resolution needs the vault.

- **Step 4** (2026-11-30): "Link to…" (`app/src/shell/links/LinkPicker.tsx`, its rows in
  `pickerRows.ts`, the editor's side in `app/src/shell/editor/linkPick.ts`) for Mod+K and the Link
  button, with "Change link…"/"Remove link" on a link; `[[`, `[[@` and Mod+K while a task title is
  edited (`TitleInput.tsx`, the `[[` field shared with the Outcome field, `useLinkSuggest.tsx`);
  title chips from one `link_states` per list (`titleChips.tsx`; the core's `LinkQuery.from` and
  `TitleMark.heading`/`text`), the card on hover and, in the detail panel, on focus
  (`useHoverCard.ts`, shared with the editor). The UI conventions it took are in R-3.6.98, marked
  assumed. *(convention)* The editor's `[[` completion keeps CodeMirror's own list, through the
  same `suggest`, `link_target` and `insertFor`; the picker's grouped list is the one field's
  (`GroupedList.tsx`).

<!-- Conventions taken during the build, so they can be revisited. -->
