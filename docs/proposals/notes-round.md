---
title: Notes round — templates, today's note, note embeds, outline, bookmarks, math, tabs and split view
status: built                # proposal | accepted | building | built | dropped
date: 2026-11-30
area: [ux, notes]
decisions: [2026-11-30-first-release-adds-templates-a-daily-note-button-note-embeds]
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"With the current scope, are there significant features from Evernote or Obsidian that we are
missing?" (product owner, 2026-11-30)

Asked which of the listed gaps go into the first release, the product owner chose the recommended
five except Evernote import ("No need for evernote import"), plus bookmarks, math and tabs
(docs/decisions/2026-11-30-first-release-adds-templates-a-daily-note-button-note-embeds.md). The
decision lists seven features with rough sizes (23 h in total) and says each is designed as a
proposal section with its questions answered by recommendation (marked assumed in the spec) unless
the owner answers first. Queue place: after friendlier linking, before LikeC4.

## Summary

- **Seven features, one proposal, eight steps, about 23 h** (the decision's sizes), smallest and
  most independent first: outline, math, today's note, bookmarks, templates, note embeds, tabs and
  split view (§6).
- **The markdown stays plain and mostly unchanged.** Embeds (`![[Note]]`, `![[Note#Heading]]`)
  are already in the format (R-3.1.23) and only start to draw. Two format changes are proposed and
  are questions: math spans become part of the parse (`$…$`, `$$…$$`, like a code span for links
  and tags, §Q16–§Q18), and notes in the templates folder hold placeholders whose tasks are not
  tasks (§Q1–§Q2).
- **The core writes everything:** template expansion, today's note, bookmark edits and the embed's
  section are vault-core functions and ops (CLAUDE.md "One implementation of the format"); the
  app draws.
- **Templates** are ordinary notes in a `templates/` folder with `{{title}}`, `{{date}}`,
  `{{time}}` and `{{date+3d}}`-style variables, the same `{{…}}` syntax the procedures proposal uses
  for its inputs. "New note from template", "Insert template" and "Add tasks from template".
- **Today's note** opens or creates the note at `daily_note` (already a config key, unused today),
  through a command, a shortcut and a row at the top of the Notes tab, using a daily template if one
  is set.
- **Note embeds** draw the note (or the heading's section) inline, read-only, framed, with "Open";
  nested embeds to depth 3, cycles shown as links; print draws them too.
- **Outline** in the note's side panel (a button below 1,100 px): the headings from the core's
  parse, the current one marked, a click or Enter jumps.
- **Bookmarks** are a plain note of links (`Bookmarks.md`, path in `config.toml`), shown as a
  section in the sidebar: notes, headings, views, files; a search is bookmarked by saving it as a
  view. Renames keep them working through the existing link rewriting.
- **Math** renders with KaTeX (already in the lockfile as Mermaid's dependency, MIT) as MathML, so
  no fonts, no stylesheet and no change to the `style-src 'self'` policy; a currency guard keeps
  `$20–$30` text.
- **Tabs and split view**: each pane has tabs holding any place (a note, Today, a project), at most
  two panes side by side, kept per device in app storage; the address stays the focused tab's
  route, so every existing link and the single-note route work unchanged; phones get no tab bar.

## Assumptions

None is taken silently: every point the decision, the spec and the earlier decisions leave open and
that a user would see is a question in §Q with a recommended answer. Under the decision's
autonomous rule the recommendations are built as answers unless the owner answers first, each
written into the spec marked as assumed on 2026-11-30 (confirmed 2026-12-08) and listed in the work file.

Checked first (`discipline decisions search` for template, daily, embed, outline, bookmark, pin,
math, katex, tab, split, obsidian): nothing turned down any of the seven. Bound by:
no Obsidian compatibility (2026-11-25-no-obsidian-compatibility: these are Obsidian-*like*
features in our own format, no Moment.js date formats, no `.obsidian/` files); one link resolver
(R-3.1.49); remote images load on request (R-3.6.36, so embeds never fetch); per-device UI state
in app storage (the language, the sidebar tab, Recent: R-3.6.5, R-3.6.1); the procedures proposal's
`{{name}}` inputs (docs/proposals/procedures.md:121), which templates share.

## Purpose fit

Section 0 of docs/SPEC.md: one place for tasks and linked notes, used daily by the product owner
"as their only task manager and notebook by the end of phase 3". These seven are what people coming
from Obsidian or Evernote reach for in the first week (a daily note, templates, embeds, an outline,
pins, formulas, two notes at once); without them the "only notebook" measure fails for notes-heavy
days. Nothing moves out of the files: templates, bookmarks and daily notes are notes agents can read
and write; only tab layout is per-device UI state, as the sidebar tab already is.

Non-goals touched: **Obsidian compatibility** is a non-goal, and nothing here promises it. Where an
Obsidian convention costs nothing (`![[Note#Heading]]`, `$…$`) it is kept because people know it;
where it would bring a foreign format in (Moment date patterns, `.obsidian/bookmarks.json`) it is
not. No permission finer than a vault is introduced: shared bookmarks are visible to all members
(§Q13).

## 1. Current state

File references are the tree on 2026-11-30 (commit 14b646e).

- **Templates.** None. `crates/vault-core/src/vault/templates.rs:1-27` holds only the files
  `allmend init` writes (AGENTS.md, Inbox, three views). `create_note { folder, name }`
  (`crates/vault-core/src/session/api.rs:1129-1134`, `session/files.rs:277`, R-3.10.15 at
  docs/SPEC.md:3539) writes `# <name>` and nothing else. The procedures proposal (accepted, not built)
  plans `{{input}}` placeholders and relative dates (`@due(+2d)`) in procedure notes
  (docs/proposals/procedures.md:121-131) and does not say how a procedure's own checklist is kept
  out of the task lists — the same problem templates have.
- **Daily notes.** `daily_note = "daily/{yyyy}-{MM}-{dd}.md"` is a config key with a default
  (`crates/vault-core/src/vault/config.rs:283-284`, `:318`, read at `:467-469`; R-3.3.4), but
  **nothing uses it**: no code expands `{yyyy}`, the value is not validated, and the token set is
  not defined anywhere (a test accepts `journal/{yyyy}.md`, config.rs:890). The agent guide says
  "Daily notes live under `daily/`" whatever the config says (`crates/vault-core/src/vault/guide.rs:76`).
  01 "Daily notes" (docs/spec/01-vault-format.md:380-384) promises an opt-in `## Completed` section;
  it is not built and stays out of this round.
- **Embeds.** The parser already reads `![[Note]]` and `![[Note#Heading]]` as `LinkKind::Embed` with
  target and heading (`crates/vault-core/src/format/inline.rs:28-60`; R-3.1.23); they backlink,
  lint and are rewritten on rename like any link (R-3.1.49). The editor draws only file embeds
  (`app/src/shell/editor/specs.ts:166-181`, `EmbedWidget` in `app/src/shell/editor/livePreview.ts:141-157`,
  `:574-576`); a note embed is marked text, not even a chip (friendlier linking left embeds out,
  specs.ts:173), as R-3.6.36 says ("A note embed (`![[Note]]`) stays a link"). The print view draws
  a note read-only from the core's parse (`NotePrint`, `app/src/shell/print/PrintViews.tsx:363-412`,
  `printLayout` in `app/src/shell/print/layout.ts`) — the natural renderer for an embed's content.
  `link_preview` (`crates/vault-core/src/session/links.rs:239`) gives a note's first lines; nothing
  gives a heading's section. Heading matching ignores case (`lint/mod.rs:294-297`).
- **Outline.** The parse has every heading with level, text and line (`Heading`,
  `crates/vault-core/src/format/mod.rs:76-90`). The note's side panel shows backlinks only
  (`app/src/shell/editor/NoteEditor.tsx:1113-1130`), though 06-ux "Notes" lists backlinks, outgoing
  links and "tasks in this note"; below 1,100 px the panel drops under the note
  (`app/src/styles.css:1683-1687`, `:2271-2276`), where an outline would be out of reach.
- **Bookmarks.** None. The Notes tab has Recent, the last 5 notes opened on the device
  (`app/src/shell/notes/recent.ts:1-14`, R-3.6.1), kept in local storage through
  `app/src/platform/deviceSettings.ts`. Saved views are notes under `views/` (R-3.2.17), and the
  search page's "Save as view" already turns a search into one (R-3.6.55).
- **Math.** Not parsed: the core runs pulldown-cmark 0.13.6 with strikethrough and tables only
  (`crates/vault-core/src/format/mod.rs:758`); `InlineKind` has strong, emphasis, strikethrough and
  code (`format/mod.rs:225-236`). pulldown-cmark has `Options::ENABLE_MATH` with `InlineMath` and
  `DisplayMath` events (pulldown-cmark-0.13.6 `src/lib.rs:544-559`, `:716-718`). **KaTeX 0.18.10
  is already in `app/package-lock.json`** (`:5045-5053`, MIT) as a dependency of Mermaid
  (`:5486`), which loads it lazily with MathML output for diagram labels; the web build already
  emits a `katex-*.js` chunk (258 KB). It is not a direct dependency
  (`app/package.json`), and its stylesheet and fonts are not shipped. The app's policy is
  `style-src 'self'` and `font-src 'self'` (`app/src-tauri/tauri.conf.json:28-30`,
  `app/src/csp.test.ts:18-20`).
- **Tabs and split.** One route in the address hash drives one main area
  (`app/src/routing/routes.ts:17-28`, `app/src/shell/views/Main.tsx:31`, `:94-108`, where the
  `NoteEditor` is keyed by vault and path). R-3.6.54 already says Mod+Enter in the one field "opens
  a note beside the open one where the layout has room; with one note pane it opens it as Enter
  does" — a second pane is anticipated but does not exist. 06-ux "Desktop specifics"
  (docs/spec/06-ux.md:470) lists "Multiple windows/tabs; split view with tasks on one side and a
  note on the other". Two things assume one view: the printable view is a module-level singleton,
  "the latest view wins" (`app/src/shell/print/printing.ts:30`, `:45-56`), and each `NoteEditor`
  loads, saves and tracks its revision on its own, so the same note open twice would race its own
  saves.
- **Commands and keys.** The one field's commands come from `app/src/shell/commands.ts` and the
  Shell; app shortcuts are `app/src/shortcuts/keymap.ts:15-28` (Mod+K, `q`, Mod+1/2, Mod+P,
  Mod+Enter, Mod+O, Mod+Shift+F); the matcher refuses Alt (R-3.6.3). The "/" menu's items are
  `app/src/shell/editor/slashMenu.ts:14-27`.

## 2. Requirements and sources

- **Math syntax.** pulldown-cmark's math: `$` opens inline math only when not followed by
  whitespace and closes only when not preceded by whitespace; `$$…$$` is display math; no rule about
  digits after the closing `$`, so `$20–$30` is math (`tests/suite/math.rs` math_test_12, math_test_32
  in pulldown-cmark-0.13.6) **(verify the digit case with a test in step 2)**. Pandoc's
  `tex_math_dollars` adds "the closing `$` must not be followed immediately by a digit", so
  `$20,000 and $30,000` stays text — https://pandoc.org/MANUAL.html#extension-tex_math_dollars
  **(verify)**. GitHub accepts `$…$`, `$$…$$`, `` $`…`$ `` and ```` ```math ```` blocks —
  https://docs.github.com/en/get-started/writing-on-github/working-with-advanced-formatting/writing-mathematical-expressions
  **(verify)**. Obsidian uses `$…$` and `$$…$$` with MathJax — https://help.obsidian.md/Editing+and+formatting/Advanced+formatting+syntax
  **(verify)**. CommonMark makes `\$` an escaped literal dollar (any ASCII punctuation) —
  https://spec.commonmark.org/0.31.2/#backslash-escapes **(verify)**.
- **KaTeX.** MIT (`node_modules/katex/LICENSE`); some glyph data in its sources carries the SIL Open
  Font License 1.1 (`node_modules/katex/src/stretchy.ts:75`), which matters only if we ship its
  fonts (§Q18) — https://github.com/KaTeX/KaTeX/blob/main/LICENSE **(verify)**. Options `output`
  (`html`, `mathml`, `htmlAndMathml`), `trust` (default false: no `\href`, `\includegraphics`),
  `maxExpand`, `maxSize`, `throwOnError` — https://katex.org/docs/options **(verify)**. `katex.render`
  builds DOM nodes rather than an HTML string — https://katex.org/docs/api **(verify)**. Size here:
  `katex.min.js` 268 KB (76 KB gzipped), `katex.min.css` 28 KB, 20 woff2 fonts 296 KB
  (measured in `app/node_modules/katex/dist`).
- **MathML Core** renders natively in Chromium 109+ (Chrome, Edge, WebView2), Firefox and WebKit
  (Safari, WKWebView, WebKitGTK) — https://developer.mozilla.org/en-US/docs/Web/MathML
  **(verify WebKitGTK's version on our Linux targets)**.
- **Accessibility.** WAI-ARIA tabs pattern (tablist, tab, tabpanel; arrows, Home, End; Delete may
  close) — https://www.w3.org/WAI/ARIA/apg/patterns/tabs/ **(verify)**; WCAG 2.2 SC 1.3.1 Info and
  Relationships, 1.4.10 Reflow, 2.1.1 Keyboard, 2.4.3 Focus Order, 2.4.6 Headings and Labels, 4.1.2
  Name, Role, Value — https://www.w3.org/TR/WCAG22/ **(verify)**. MathML is exposed to screen
  readers (VoiceOver natively, NVDA with MathCAT) — https://www.w3.org/TR/mathml-core/ **(verify)**.
- **CodeMirror 6** keeps two views of one document in step by forwarding transactions —
  https://codemirror.net/examples/split/ **(verify)**.
- **Browser-reserved keys.** Chromium does not let a page take Ctrl+N, Ctrl+T, Ctrl+W or Ctrl+Tab
  (https://bugs.chromium.org/p/chromium/issues/detail?id=33056) **(verify)**; Ctrl+Shift+D
  ("bookmark all tabs") can be taken by a page that calls `preventDefault` **(verify)**.

## 3. Design

Common to all seven *(convention)*: every string from the catalogues, written natively for the
12 locales (R-3.6.6, CLAUDE.md); dates in files are ISO `YYYY-MM-DD`, dates on screen through
`Intl` (R-3.6.7); "today" is the device's day (R-3.6.32) in the app and the vault's zone through
the CLI and MCP; every write goes through a core op with the actor recorded and an undo
(CLAUDE.md "Every write has an actor").

### 3.1 Templates (~4 h)

**What the user sees.** In the notes tree's "+" and a folder's menu, "New note from template…";
in the one field, the command "New note from template"; in the "/" menu, "Template" (inserts one at
the cursor); in a task list's "…" menu, "Add tasks from template…". Each opens a picker of the
template notes by title (the one field's combobox and ranking, *(convention)*), then, for a new
note, the usual name dialog. A template is edited like any note.

**Stored where.** Template notes live in the folder `templates = "templates"` names in
`config.toml` (a new key, default `templates`, a portable folder path outside `.allmend/`, R-3.3.4)
(§Q1). A template is an ordinary markdown note; `allmend init` creates no templates and no folder
*(convention: nothing a user didn't ask for)*. Example:

```markdown
---
tags: [meeting]
---
# Meeting

Date: {{date}}

## Agenda

## Actions
- [ ] Send the notes @due({{date+1d}})
```

**Variables** (§Q3): `{{title}}` (the new note's name), `{{date}}` (ISO date), `{{time}}` (`HH:MM`,
24 h), `{{date+Nd}}`, `{{date-Nd}}`, `{{date+Nw}}` and `{{date+Nm}}` (whole days, weeks, months
from `{{date}}`), and `{{cursor}}` (removed; where the editor's cursor lands when the app inserts).
`{{date}}` is the template's date: today, except for a daily note, where it is that note's day.
Names compare ignoring ASCII case and spaces inside the braces. Anything else in `{{…}}` stays as
written, so a procedure's inputs (`{{client}}`, procedures.md:121) pass through untouched and a
later "Start procedure" fills them. No localised dates in files: weekday and month names would need
a locale in the core and would make the same template write different files on different devices
(E4); a template that wants a weekday can use the date the UI formats on screen.

**Template notes are not live content** (§Q2): the core marks every note under the templates
folder as a template in the index. Its tasks are not tasks (no task lists, queries, agenda, Today,
reminders or recurrence), its `{{…}}` inside tokens is not a malformed token for `allmend lint`,
and its links still backlink (so renames keep them right). It is searchable and shown in the tree
(§Q1). The same flag is what procedures need for their step lists *(note for procedures.md)*.

**Core API** (vault-core only; the UI never assembles the text):
- `expand_template(text, vars) -> String`, pure: replaces the known variables, strips the
  frontmatter `id:` line and every `@id(…)` token (a copy would only be renumbered later by
  R-3.1.30, churning the source), replaces the first level-1 heading with `# <name>` (or adds one
  when there is none, as `create_note` does) *(convention: the template's own title, "Meeting
  template", is how it is found in the picker, not what the new note is called)*; returns the text
  and the cursor offset of `{{cursor}}`.
- `Op::CreateNote { folder, name, template: Option<VaultPath> }` (one new field; R-3.10.15
  otherwise unchanged): the expanded template instead of `# <name>`.
- `Op::AddTasksFromTemplate { template, target }`: the template's task lines (with their subtasks
  and the lines under them, R-3.1.19) expanded and written where `create_task` would put a task in
  that place (inbox, project, note), in one change (§Q4).
- `template_text(path, vars)` for "Insert template": the expanded body without frontmatter and
  title, which the editor inserts at the cursor as one ordinary edit (as the picker inserts
  `link_for`'s text, R-3.6.98).
- CLI `allmend note new <title> --template <name>` and `allmend templates`; the MCP `write_note`
  gains nothing — agents can read templates as notes; a `create_note` MCP tool is not added here
  *(convention: no new MCP surface without a need)*.

**Localisation, accessibility.** The picker is the one field's combobox (R-3.6.54). Variables are
English words in every locale *(convention: they are syntax, like `@due`)*; the help text that
lists them is translated.

### 3.2 Today's note (~2 h)

**What the user sees.** "Today's note" in the one field's commands (Go to), a shortcut (§Q6),
and a "Today's note" row at the top of the Notes tab, above Recent (§Q7). It opens the note for
today at the `daily_note` path, creating it first if it doesn't exist; on phones the row is in the
drawer's Notes tab. The created note uses the daily template (§Q5), else holds `# 2026-11-30`
(§Q8).

**Stored where.** The path pattern is the existing `daily_note` key. Its tokens are defined now
(§Q8): `{yyyy}`, `{MM}`, `{dd}`, and literal text; the result must be a portable path ending in
`.md` (R-3.1.1). A new optional key, `daily_template = "templates/Daily.md"`, names the template
(§Q5). The pattern keeps single braces (`{yyyy}`) as it already is in every `config.toml`, distinct
from the `{{…}}` variables inside templates *(convention: no migration of an existing key)*.

**Core API.**
- `daily_note_path(date) -> Result<VaultPath>`, pure, with a property test (any date gives a
  portable path that parses back to the same date for the default pattern).
- `Op::OpenDailyNote { date }`: returns the path; writes only when the note is missing (then a
  change with the actor, undoable, the folder made as needed). Idempotent, so two devices creating
  it offline produce the same path and the merge keeps both texts (section 3.4, "never lose an edit").
- An invalid pattern is not an open error (that would stop vaults that open today); the command
  says "The daily note path in config.toml isn't valid: …" and `allmend lint` reports
  `daily-note-pattern` *(convention)*.
- CLI `allmend daily [--date YYYY-MM-DD]` prints the path (creating the note); MCP: none in this
  round (agents use `append_to_note` with the path the guide names).
- The agent guide's line "Daily notes live under `daily/`" (guide.rs:76) is generated from the
  config's pattern instead *(fix: CLAUDE.md "Claims match the code")*.

### 3.3 Note embeds (~4 h)

**What the user sees.** Off the cursor's line, `![[Note]]` alone on its line draws as a framed,
read-only block: a header with the note icon, the title (`Title › Heading` for a section) and
"Open"; then the note's body as it reads in the normal view (headings, lists, checkboxes, chips,
tables, code, diagrams, images, query blocks as lists). The embedded note's frontmatter and its
own title heading are left out (the header shows the title) *(convention)*. On the cursor's line
the embed shows as typed, as file embeds do (R-3.6.36). `![[Note#Heading]]` draws the section: from
that heading (matched ignoring case, as lint does) to the next heading of the same or a higher
level. An embed inside running text draws as a link chip, not a block (§Q11).

- **Read-only** (§Q9): no cursor goes in; checkboxes show state but don't toggle; links in it open
  as links do; "Open" (and Mod+Enter on the line) opens the source note at the section's line. A
  double-click opens it too *(convention)*.
- **Missing:** "“Note” isn't in this vault" (R-3.6.36's wording); a missing heading: "“Heading”
  isn't in “Note”", with "Open" to the note.
- **Live:** the embed redraws when the embedded note changes (the vault revision, as chips do,
  R-3.6.96).
- **Depth and cycles** (§Q10): embeds inside an embed draw to a depth of 3; deeper ones, and any
  embed of a note already being drawn above it (a cycle, the note embedding itself), draw as link
  chips with "Embedded above" or "Too deeply embedded" as their name.
- **Size:** an embed draws at most its first 300 lines, then "Show the rest in the note" (opens
  it) *(convention; a number to revisit in step 6's benchmark)*.

**Core API.** `embed(from, link) -> Embed { path, title, heading, start_line, text, truncated }`:
the resolved note (R-3.1.49), the section's text cut by the parse's headings, line-aligned, so the
app parses it with `parseNote` and renders it with the print view's read-only renderer
(`NotePrint`'s parts, generalised into one `ReadOnlyNote` used by print and embeds,
*(convention)*). No new syntax; no write.

**Print** draws embeds as on screen, with the same depth rule, waiting for them as for images
(R-3.6.52's 10 s) *(convention)*.

**Accessibility.** The block is a `role="group"` named "Embedded note: <title>"; "Open" is a
button; the embed's content is in the reading order. A screen reader in the editor's text reads the
group's name, not the syntax.

**Interaction with friendlier linking.** The preview card (R-3.6.97) on an embed's header shows as
on a chip; "Copy link" on a note gains no embed variant *(convention)*; the "Link to…" picker gets
no "embed" mode in this round (typing `!` before `[[` is enough) *(convention)*.

**Agents.** Nothing changes for agents: `read_note` returns the raw text with `![[…]]`. The guide
gains one line: "`![[Note]]` on its own line shows that note's text inside this one in the app."

### 3.4 Outline (~2 h)

**What the user sees.** "Outline" in the note's side panel, above Backlinks (§Q12): the note's
headings, indented by level (H1 to H6), the heading the view's top is in marked. A click or Enter
on one puts the cursor at the heading's line and scrolls it to the top of the view. Empty: "No
headings". Below 1,100 px the side panel is under the note, so the note bar gets an "Outline"
button that opens the same list as a popover (Escape closes; focus returns) *(convention)*. In
source mode the outline works the same.

**Data.** `ParsedNote.headings` from the parse the editor already runs on every edit (R-3.6.49): no
new core call; the list updates as headings are typed. A heading's text is shown without markup
(as the core gives it).

**Accessibility.** A `nav` landmark named "Outline" with a nested list (levels by nesting, so
screen readers announce them); the current one has `aria-current="location"`. Keyboard: Tab into the
list, arrows move (a roving tab index, as the notes tree) *(convention)*.

**Performance.** A list of the headings (hundreds at most); the "current heading" follows scrolling
with one `IntersectionObserver`-free computation from the view's top line, throttled to animation
frames *(convention)*.

### 3.5 Bookmarks (~3 h)

**What the user sees.** A "Bookmarks" section in the sidebar (§Q14), listing the bookmarked notes,
headings, views and files by title, in the order kept; a click opens the item (a view as its task
list, a file as its page). "Bookmark" / "Remove bookmark" in every note's "…" menu, the tree's
row menu, a view's "…" menu and a file's menu; the one field's command "Bookmark this note". The
section's own "…" offers "Edit bookmarks" (opens the note). Items can be reordered by drag and by
Alt-free keys (Mod+Shift+Up/Down on a focused row) *(convention)*. A bookmarked target that no longer
exists shows its link text with a "missing" mark and "Remove bookmark".

**A bookmarked search** is a saved view (§Q15): the search page's "Save as view" (R-3.6.55) gets a
"Bookmark it" checkbox, ticked by default when started from "Bookmark this search" on the page.
No new kind of stored search.

**Stored where** (§Q13, the main storage question): a note, `Bookmarks.md` at the vault root (a
new config key `bookmarks = "Bookmarks.md"`), one link per list item:

```markdown
# Bookmarks

- [[Q3 plan]]
- [[Handbook#Onboarding]]
- [[views/Invoices]]
- [[attachments/Floor plan.pdf]]
```

Why a note: it is plain markdown agents can read and edit; renames and moves rewrite its links
through the one resolver (R-3.1.49), so a bookmark never breaks on a rename; it syncs and merges
line by line, so two devices adding bookmarks keep both (section 3.4). Lines that are not link list
items are kept and ignored by the section *(convention)*. The file is created on the first
"Bookmark" (a change by the user, undoable).

**Core API.** `bookmarks() -> Vec<Bookmark { link, state }>` (the list items' first link each,
resolved with `link_states`, R-3.10.38); `Op::Bookmark { target }` appends `- <link_for(target)>`
(the friendlier-linking `link_for`, so the written link resolves back); `Op::Unbookmark { line }`
removes that one line; `Op::MoveBookmark { line, before }` moves one line. Each is a minimal write
(CLAUDE.md).

**Accessibility, localisation.** A `nav` named "Bookmarks" with a list of links; the missing mark
has text ("missing") for screen readers. The file name is a config value whose default and its
`# Bookmarks` heading are English in every locale, as `Inbox.md` is *(convention)*; the sidebar's
heading is translated.

### 3.6 Math (~2 h)

**Format (core).** The parse turns on `Options::ENABLE_MATH` and exposes `math: Vec<MathSpan {
display, span, content_span }>` (left out of the JSON when empty), with one extra rule from pandoc:
inline math whose closing `$` is followed by a digit is not math (the currency guard, §Q16).
Nothing inside math is a link, tag or inline style, as for a code span (R-3.1.8 extended; §Q17).
A `\$` stays a literal dollar (CommonMark). Inside a task title math reads as text; tokens are
parsed as today *(convention: the task line grammar is untouched)*. Property tests: round trip
unchanged; text without `$` parses exactly as before; any prose with currency amounts in the
forms `$5`, `$5 and $10`, `$20–$30`, `5 $`, `US$5`, `CHF 5.–` produces no math.

**What the user sees** (§Q18). Off the cursor, inline math draws as the formula (the source shows
when the cursor is inside or beside it, per span like link chips, R-3.6.96); `$$…$$` on its own
lines draws as a centred block, its source showing when the cursor is in it (as Mermaid's,
R-3.6.48). A formula KaTeX can't read shows its source in the error colour with the message as
its tooltip and accessible description. The "/" menu gets "Math" (inserts `$$`, an empty line with
the cursor on it, `$$`). Task lists, titles, the preview card and search snippets show the source
as text *(convention: no KaTeX outside the editor and print)*.

**Rendering.** KaTeX becomes a direct dependency at the version Mermaid already pulls (0.18.10,
pinned, one copy), loaded lazily when a note shows math (as Mermaid is). Options: `output:
"mathml"` (§Q18), `trust: false`, `throwOnError: false` with our own error drawing, `maxExpand:
1000`, `strict: "ignore"` *(convention, verify each against https://katex.org/docs/options)*. It
renders through `katex.render` into the widget's element, never `innerHTML` of a string
*(convention)*. With MathML output no KaTeX stylesheet or font is shipped and the policy stays
`style-src 'self'; font-src 'self'` (csp.test.ts pins it). `make app-licences` checks KaTeX's
`MIT`; a supply-chain note goes in the decision (E6).

**Print** draws math as on screen (MathML prints natively).

**Accessibility.** MathML carries the formula's structure to screen readers; KaTeX's MathML keeps
the TeX source in an `annotation`, used as the fallback name *(verify reader support)*.

**Performance.** One KaTeX call per changed formula (widgets compare equal by source, as chips do);
a note with 500 formulas renders under 100 ms on first draw, viewport-only afterwards **(verify in
step 2's benchmark)**.

### 3.7 Tabs and split view (~6 h)

**What the user sees.**
- **Tabs:** a tab strip above the main area, shown once a second tab is open (§Q20). A tab holds
  any place the address can name — a note, Today, a project, a view, the search page (§Q19) — with
  its title and a close button. Ways to open in a new tab: Mod+click or middle-click on a link,
  note, task's "Open note", search hit or tree row; "Open in new tab" in the tree's and the link
  card's menus. A plain click opens in the current tab, as today. Closing the last tab leaves Today.
- **Split:** "Open to the side" (menus, the link card, and Mod+Enter in the one field, which
  R-3.6.54 already promises) opens a second pane to the right, each pane with its own tab strip.
  At most two panes, side by side (§Q21). Drag a tab to the other pane to move it; closing a pane's
  last tab closes the pane. The divider is draggable and keyboard-movable (a `separator` with
  arrow keys), its position remembered.
- **Focus:** the pane last clicked or focused is the active one; it has a visible accent. The
  address, the window title, Mod+P (print), Mod+F (find), the one field's "open" and every
  navigation act on the active pane's active tab.
- **Phones and narrow windows** (§Q22): below 768 px no tab strip and no split; the open tabs are
  listed in the one field's empty state under "Open tabs", and a second pane closes into a tab.
  Between 768 and 1,100 px tabs work; split needs at least 1,100 px of main area *(convention)*,
  else "Open to the side" opens a tab.
- **Shortcuts** (§Q23): desktop Mod+W closes the tab, Ctrl+Tab / Ctrl+Shift+Tab move between tabs,
  Mod+\ splits or joins; on the web the browser keeps Mod+W and Ctrl+Tab, so there they are the
  tab's close button and commands in the one field.

**Stored where** (§Q24). The panes, their tabs (each a route), the active ones and the divider's
position are per-device UI state in app storage (`deviceSettings`, as Recent and the sidebar tab,
R-3.6.1), restored at the next start; a tab whose note or vault is gone is dropped on restore. No
vault file holds it: it is a device's window layout, not content, and differs per screen size. It
is never synced *(convention)*.

**Routing** (§Q26). The hash stays the active tab's route, so `#/notes/<path>?line=3` and every existing
address (and R-3.6.2's "unknown shows Today") behave as today: following a link replaces the active
tab's route and pushes browser history as now. Back and forward move within the active tab *(as a
browser tab does)*. `routes.ts` gains nothing; a new `layout.ts` holds the panes and tabs.

**One document per note.** The same note open in two tabs or panes shares one document: the second
editor follows the first's transactions (CodeMirror's split-view pattern, §2), so there is one
save path, one revision and no self-conflict *(convention, technical)*. Inactive tabs keep no
editor mounted, only their route, cursor and scroll line *(convention: memory stays flat with many
tabs)*; switching back restores them. Unsaved edits are flushed when a tab closes (the existing
unsaved-edit path, `app/src/shell/editor/unsaved.ts`).

**Singletons made per pane.** The printable view (printing.ts:30) registers per pane and Mod+P
prints the active pane's *(convention)*; the find bar is per editor already.

**Max tabs** (§Q25): no limit; above 12 the strip scrolls sideways with its overflow menu.

**Accessibility.** Each strip is a WAI-ARIA `tablist` (arrows, Home, End; Delete closes the focused
tab), each tab named by its title (and "Unsaved" is never needed: edits save as typed); each close
button "Close “<title>”". Each pane is a `region` named "Left pane" / "Right pane"; F6 moves between
the sidebar and the panes *(convention)*. Opening or closing a pane moves focus predictably into it
or back to the other (WCAG 2.4.3).

**Print** prints the active pane's active tab.

### 3.8 The 12 locales

About 60 new strings: the template picker and its commands, the variables' help, "Today's note"
and the daily-note errors, the embed header, "Open", the missing, cycle and depth names, "Outline",
"No headings", "Bookmarks", "Bookmark", "Remove bookmark", "Edit bookmarks", "Bookmark it", the
math error, "Math" in the "/" menu with keywords ("math, formula, equation"; "Formel, Gleichung" in
de), the tab and pane names, "Open in new tab", "Open to the side", "Close “{title}”", "Open
tabs". Each written for its market (de-CH without ß), established register and terms (SPEC
section 5); final wording by the step's native pass. The i18n completeness check covers them.

### 3.9 Performance (summary)

- Embeds: one `embed` call per embed per revision, cached by (path, heading, revision); depth 3 and
  300 lines cap the work; widgets only in the viewport (CodeMirror).
- Math: lazy KaTeX chunk; widgets equal by source.
- Outline: from the parse already made; no extra call.
- Bookmarks: one `bookmarks()` per revision, index lookups only.
- Tabs: only active tabs mount an editor; the restore reads one storage key.
- Budgets pinned by tests: a note with 50 embeds and 500 formulas keeps the editor's update under
  16 ms per keystroke after the first draw **(verify the numbers in steps 2 and 6)**.

## 4. Options considered

- **Templates in a vault folder vs per device vs `.allmend/templates/`.** Per device loses them
  across devices and hides them from agents; `.allmend/` is not indexed, so links in templates would
  not be rewritten on renames. A visible configurable folder chosen (§Q1).
- **Template variables: our `{{…}}` vs Obsidian's Moment patterns (`{{date:YYYY-MM-DD}}`) vs
  Templater's JavaScript.** Moment patterns bring a foreign format and locale-dependent output;
  scripts are code in notes (E7). A small fixed set chosen, shared with procedures.
- **Template tasks as real tasks vs not tasks.** Real tasks would put "Send the notes
  @due({{date+1d}})" into Today and lint. Not tasks chosen (§Q2).
- **Daily note tokens: keep `{yyyy}` vs move to `{{date}}`.** Moving would rewrite existing
  configs; kept.
- **Embeds editable in place vs read-only.** In-place editing means a second editor inside the
  first, two save paths in one view and an easy way to change a note without seeing it; the
  decision says read-only. Read-only chosen (§Q9).
- **Embed renderer: a nested CodeMirror vs the print renderer.** The print renderer already draws a
  note read-only from the core's parse; reusing it keeps one renderer for "a note as it reads".
- **Bookmarks in a note vs `.allmend/bookmarks.json` vs per device.** JSON needs its own rename
  handling and merge rules and is invisible to agents; per device is lost on the phone. A note
  chosen (§Q13).
- **A bookmarked search as its own stored query vs a saved view.** Views already are saved searches
  with a page, a sidebar list and agent access. Saved view chosen.
- **Math with MathML output vs KaTeX HTML+CSS+fonts vs MathJax.** HTML output looks the same in
  every engine but needs the stylesheet, 296 KB of fonts and inline styles (to check against
  `style-src 'self'`); MathJax is larger (several MB with fonts) **(verify)** and a new dependency,
  whereas KaTeX is already in the tree. MathML recommended (§Q18).
- **Math syntax: `$`/`$$` vs only `$$` and `` $`…`$ `` vs a fenced ```` ```math ```` block.** The
  decision names `$…$` and `$$…$$`; a guard keeps currency text (§Q16).
- **Tabs as separate windows** (06-ux "Multiple windows"): a Tauri window per note is heavier and
  absent on the web; tabs first, windows later.
- **Tab state in the vault vs per device.** A layout file in the vault would sync one device's
  window layout to a phone and churn history on every tab switch. Per device chosen.

## 5. Tests and verification

- **Core unit tests:** `expand_template` for each variable, month ends (`{{date+1m}}` on 31 Jan),
  unknown `{{x}}` kept, `id:` and `@id` stripped, the title replaced or added; `create_note` with a
  template; `AddTasksFromTemplate` into inbox, project and note; template notes' tasks absent from
  `query_tasks`, `agenda` and lint; `daily_note_path` for the default and other patterns, invalid
  patterns; `OpenDailyNote` idempotent and writing once; `embed` for whole notes, sections (case,
  nested levels, the last section, a missing heading), truncation; `bookmarks` and the three ops
  each a one-line change; math spans for pulldown's cases plus the digit guard; links and tags
  inside math not read.
- **Core properties (proptest):** parse then write changes nothing with math enabled; a text with
  no `$` parses identically with and without math (the old parse pinned as the oracle); for any
  vault, a bookmark of any note resolves to it after any rename (R-3.1.49); expanding a template
  without variables returns it unchanged but for the title line; `daily_note_path` is portable.
- **App unit (vitest, fast-check):** embed specs (alone on a line vs inline), depth and cycle cut
  (a property over random embed graphs: drawing always terminates and draws each note at most once
  per chain); outline from parsed headings and current-heading tracking; bookmark section order and
  missing items; math widgets (error, equal by source), the "/" Math item; layout state: open, close,
  move between panes, restore dropping gone notes (a property: any sequence of actions leaves at
  least one tab and at most two panes); two editors on one note produce one save; the shortcuts'
  chords don't collide (keymap test); no error logs (the test helper).
- **Real services:** none new; the CSP test pins `style-src 'self'` and `font-src 'self'`.
- **i18n:** completeness for the 12 locales; the "/" keywords.
- **E2e (Playwright, desktop and web):** make a template, "New note from template" → the file has the
  expanded date; "Today's note" twice → one file; embed a section, edit the source in a second pane,
  the embed updates; a cycle draws as a link; outline click jumps; bookmark a note, rename it, the
  bookmark still opens it; `$x^2$` renders and `$20–$30` stays text; open three tabs and a split,
  restart, the layout is back; Mod+P prints the active pane; phone width has no tab strip.
- **Verification:** screenshots of each feature in both themes and at phone width; the review loop
  on the touched units; `make check` by the main session.

## 6. Build steps

Queue place: after friendlier linking, before LikeC4 (the decision). Smaller, independent steps
first; each ships and gates on its own.

| # | Step | Estimate |
|---|---|---|
| 0 | Decisions (the §Q answers or assumptions; KaTeX as a direct dependency), spec edits (R-3.1.x math and template notes, R-3.3.4 keys, R-3.6.36 embeds, R-3.6.52 print, R-3.6.54 Mod+Enter, new R-3.6.x per feature; 01 "Daily notes", "Links"; 06 "Notes", "Information architecture", "Desktop specifics"), the work file; verify the §2 sources | 0.5 h |
| 1 | Outline: side panel section, narrow-width popover, current heading, keyboard; tests | 1.5 h |
| 2 | Math: core math spans with the currency guard and properties; KaTeX (MathML) widgets inline and block, errors, "/" Math, print; CSP and licence checks; benchmark | 2 h |
| 3 | Today's note: `daily_note_path`, `Op::OpenDailyNote`, lint rule, guide line from the config, CLI `allmend daily`; command, shortcut, Notes-tab row; tests | 1.5 h |
| 4 | Bookmarks: config key, `bookmarks()`, the three ops; sidebar section, menus, reorder, missing items; "Bookmark it" in Save as view; tests incl. the rename property | 3 h |
| 5 | Templates: config key, template flag in the index (tasks and lint), `expand_template`, `CreateNote.template`, `AddTasksFromTemplate`, `template_text`; picker, "New note from template", "/" Template, "Add tasks from template", daily template hook-up; CLI; tests | 4 h |
| 6 | Note embeds: core `embed`; `ReadOnlyNote` out of `NotePrint`; block widget, header, Open, missing, depth/cycle/size limits, print; tests incl. the graph property; benchmark | 4 h |
| 7 | Tabs and split view: layout state and storage, tab strips, two panes, divider, focus and active pane, routing through the active tab, one document per note, per-pane print, shortcuts, phone behaviour; tests | 6 h |
| 8 | The 12 catalogues written natively (each step adds English keys; this pass writes the others); e2e journeys on desktop and web; screenshots; the review loop on the touched units; README claims | 0.5 h |
|   | **Total** | **23 h** |

## Q. Questions for the user

Each recommended answer is built as an assumption unless answered first (the decision's rule).

**Templates**

1. **Where templates live, and whether the tree shows them.** Options: (a) a `templates/` folder,
   its path a `config.toml` key, shown in the notes tree like any folder so templates are edited
   like notes *(recommended)*; (b) the same folder hidden from the tree, as `views/` is, edited from
   the template picker's "Edit"; (c) any note marked `type: template` in its frontmatter, wherever it
   is.
2. **Whether a template's tasks count as tasks.** (a) No: tasks in template notes stay out of every
   task list, query, reminder and lint check; links in them still backlink and follow renames
   *(recommended)*; (b) yes, they are ordinary tasks (they would show in Today with unexpanded
   dates).
3. **The variables.** (a) `{{title}}`, `{{date}}`, `{{time}}`, `{{date±N d/w/m}}` and `{{cursor}}`,
   ISO dates only, unknown `{{…}}` kept as written for procedures *(recommended)*; (b) also
   localised forms (`{{weekday}}`, `{{long date}}`) written in the device's language; (c) Obsidian's
   `{{date:FORMAT}}` patterns.
4. **What "new task from a template" means.** (a) "Add tasks from template…" in a task list's menu
   adds the template's tasks (with subtasks) to that list's place, dates expanded *(recommended)*;
   (b) leave task templates to procedures (accepted proposal, later) and build only note templates
   now.

**Today's note**

5. **Whether the daily note uses a template.** (a) Yes, when `daily_template` in `config.toml`
   names one; "Use as daily template" in a template's menu sets it; without one, an empty note with
   its date heading *(recommended)*; (b) always the template named `Daily` in the templates folder
   if it exists; (c) never.
6. **The shortcut.** (a) Mod+Shift+D (taken from the browser's "bookmark all tabs" on the web)
   *(recommended)*; (b) no shortcut, the command and the Notes-tab row only; (c) a single key, `n`,
   outside fields (as `q` is).
7. **Where the button is.** (a) A "Today's note" row at the top of the Notes tab, above Recent, plus
   the command *(recommended)*; (b) a button in the Today page's header; (c) both.
8. **Default path and title.** (a) Keep the default `daily/{yyyy}-{MM}-{dd}.md` with the tokens
   `{yyyy}`, `{MM}`, `{dd}`, and the heading `# 2026-11-30` (ISO, the same for every device and
   agent) *(recommended)*; (b) the same path with a heading in the creating device's language
   ("Monday, 30 November 2026"); (c) no heading (the title is then the file name, R-3.1.7).

**Embeds**

9. **Editing an embedded note.** (a) Read-only, with "Open" (and double-click) to edit the source
   *(recommended; the decision says read-only)*; (b) read-only, but checkboxes in it complete their
   tasks in the source note; (c) editable in place.
10. **Nested embeds and cycles.** (a) Draw nested embeds to depth 3; deeper ones and cycles show as
    link chips saying why *(recommended)*; (b) no nesting: an embed inside an embed is always a
    link; (c) depth 1 plus 300-line cap only.
11. **An embed inside a sentence** (`see ![[Note]] for more`). (a) Draws as a link chip; only an
    embed alone on its line draws as a block *(recommended)*; (b) draws as a block, breaking the
    line visually.

**Outline**

12. **Where the outline sits.** (a) In the note's side panel above Backlinks, with an "Outline"
    button in the note bar below 1,100 px *(recommended)*; (b) a toggle panel left of the note;
    (c) a sidebar tab.

**Bookmarks**

13. **Where bookmarks are kept.** (a) A note, `Bookmarks.md` at the vault root (path in
    `config.toml`), one link per line: synced to every device, readable by agents, renames keep it
    right; in a shared vault every member shares it *(recommended)*; (b) per device in app storage,
    like Recent; (c) one note per person in a shared vault (needs a person's handle in a file path;
    later, with shared vaults).
14. **Where bookmarks show in the sidebar.** (a) A "Bookmarks" section at the top of the Notes tab,
    above Recent, hidden while empty *(recommended)*; (b) above both tabs, always visible (takes
    room from both); (c) in both tabs.
15. **What "bookmark a search" is.** (a) Saving it as a view (Save as view, R-3.6.55) with "Bookmark
    it" ticked; the view is then the bookmark *(recommended)*; (b) a stored search text in the
    bookmarks note, opening the search page.

**Math**

16. **Dollar signs in prose (currency).** (a) `$…$` is math only when the opening `$` is not followed
    by a space, the closing `$` is not preceded by a space and **not followed by a digit** (pandoc's
    rule), so `$5 and $10` and `$20–$30` stay text; `\$` is always a dollar *(recommended)*;
    (b) pulldown-cmark's rule without the digit guard (`$20–$30` becomes math); (c) only `$$…$$`
    and `` $`…`$ `` are math, never single `$`.
17. **What math hides.** (a) Like a code span: a `#tag` or `[[link]]` inside `$…$` is no tag or link
    (R-3.1.8 extended), which agents and lint follow too *(recommended)*; (b) math is drawing only:
    tags and links inside it still count.
18. **How formulas look.** (a) KaTeX rendering to MathML, drawn by the platform's own math engine:
    no extra fonts or styles, small, accessible; the look varies a little between Chromium and
    WebKit *(recommended)*; (b) KaTeX's HTML with its stylesheet and fonts (~330 KB more,
    identical everywhere, a CSP check needed); (c) MathJax.

**Tabs and split view**

19. **What a tab can hold.** (a) Any place (a note, Today, a project, a view, search), so "tasks on
    one side and a note on the other" (06-ux "Desktop specifics") works too *(recommended)*;
    (b) notes only; other places replace the active note tab.
20. **When the tab strip shows.** (a) Only when two or more tabs are open, so the app looks as today
    until someone opens a second *(recommended)*; (b) always.
21. **Split direction and count.** (a) Two panes side by side, no more *(recommended; the decision
    says two)*; (b) side by side or stacked, chosen per split; (c) any number.
22. **Phones (below 768 px).** (a) No tab strip and no split; open tabs are listed in the one field's
    empty state ("Open tabs") *(recommended)*; (b) a compact tab strip; (c) tabs off entirely on
    phones, every open replaces the current page.
23. **Tab shortcuts.** (a) Desktop: Mod+W close, Ctrl+Tab / Ctrl+Shift+Tab next and previous, Mod+\
    split; web: the browser keeps Mod+W and Ctrl+Tab, so there only Mod+\ and the commands
    *(recommended)*; (b) commands and the mouse only, the same everywhere.
24. **Whether tabs come back after a restart.** (a) Yes, per device: the tabs, panes, divider and the
    cursor of each tab, as left; notes gone since are dropped *(recommended)*; (b) no, the app opens
    on Today with one tab (R-3.6.2).
25. **A limit on tabs.** (a) No limit; the strip scrolls with an overflow menu past 12; inactive tabs
    cost no memory *(recommended)*; (b) at most 10, the least recently used closing.
26. **The existing single-note address** (`#/notes/<path>`). (a) Unchanged: it opens in the active
    tab (as now it opens in the one main area), so links, bookmarks in browsers and the CLI's
    `--gui` keep working *(recommended)*; (b) an address that names the whole layout (panes and
    tabs), shareable between devices.

**Order**

27. **Build order inside the round.** (a) Outline, math, today's note, bookmarks, templates, embeds,
    tabs and split (smallest and most independent first; the larger two last) *(recommended)*;
    (b) the decision's order (templates first).

## Q-a. Answers

Not yet answered by the owner. Under the standing autonomous rule ("for ambiguities, highlight them
to me, but take your recommendation among suggestions", product owner, 2026-11-30), every question
is built on its recommended answer. Each is written into the spec as `(assumed 2026-11-30, not
confirmed)` in the step that builds it, listed in the work file, and asked at the next check-in. The
user-visible or format-touching ones to confirm first: Q2 (template tasks don't count), Q13 (bookmarks
in a shared `Bookmarks.md`), Q16 and Q17 (math changes how `$…$` parses), Q19 to Q24 (tabs).

## Built

<!-- Conventions taken during the build, so they can be revisited. -->

**Step 1, Outline (2026-11-30).** Built as §3.4 and §Q12 (a): `app/src/shell/editor/outline.ts` (since 2026-12-04 `outlineTree.ts`)
(the tree and the current heading, pure) and `Outline.tsx`; spec R-3.6.101. Conventions:
- The side panel became two landmarks: the outline's `nav` named "Outline", then "Linked from"
  as its own `complementary` (it keeps its name, so nothing that finds it changed).
- A skipped level nests one deep (an H3 right after an H1 sits under the H1).
- The current heading is the last one at or above the first line in view; it is measured from
  CodeMirror's line blocks on any scroll in the page (capture), once per animation frame, and
  set at once on a jump.
- The narrow popover closes on a pick, Escape (focus back to the button) or a press elsewhere;
  the button is shown by CSS below 1,100 px only; neither prints.

**Step 2, Math (2026-11-30).** Built as §3.6 and §Q16–§Q18 (a): core `MathSpan` in `ParsedNote.math`
(pulldown-cmark's `ENABLE_MATH` plus the digit guard), `app/src/shell/editor/math.ts`, the
`MathWidget` in `livePreview.ts`, "/" Math, print; spec R-3.1.73, R-3.1.8, R-3.6.102, R-3.6.99,
R-3.6.52; decision 2026-11-30-katex-becomes-a-direct-dependency-drawing-formulas-as-mathml.
§2's "(verify the digit case)" is verified by a test (pulldown-cmark alone reads `$20–$30` as
`20–`). Conventions:
- The guard is applied after pulldown-cmark pairs the dollars: a refused span is text (its links
  and tags read as before), and a later formula on the line still counts (`$20–$30, then $x$`).
  Inline styles inside a refused span are not recovered for the editor (a rare case: a price,
  then emphasis, then a digit right after a `$`); its heading and link text reads without the
  markup, as before math (fixed in step 6, when the property test found `# Head $5 **bold** ($5)`
  keeping its `**`).
- A heading's and a link's text keep a formula as written (`$…$`), so titles don't change.
- `throwOnError: true` and the app's own error drawing, instead of the proposal's `false` (see the
  decision).
- Display math alone on its lines (white space around it allowed) is a block; display math
  inside a line, a list item's marker line or a quote draws in the line, in display mode.
- A formula in a table cell draws in the grid; the source of a formula shows in the code font
  while it is being edited.
- Benchmarks: the core parse of a 2,000-line note with 500 formulas within 16 ms
  (crates/vault-wasm/js/test/wasm.test.ts), its specs and decorations about 1 ms, KaTeX drawing
  500 formulas about 40 ms in the test DOM (bound 100 ms).
- en-GB names the item "Maths".

**Step 3, Today's note (2026-11-30).** Built as §3.2 and §Q5–§Q8 (a): `daily_note_path`,
`Op::OpenDailyNote`, lint `daily-note-pattern`, the guide line, `allmend daily`; the app's row,
command and Mod+Shift+D (`app/src/shell/notes/daily.tsx`); spec R-3.1.74, R-3.3.98, R-3.6.103,
R-3.3.4, R-3.1.54, R-3.6.1, R-3.6.3; decision
2026-11-30-the-daily-note-pattern-is-checked-where-it-is-used-and-the-a. Conventions:
- `open_daily_note` returns the note in `created` whether it made it or found it; it writes
  nothing when a note has the path in any letter case.
- The step-5 hook is `session::files::daily_note_text(date)`: the daily template's expansion goes
  there.
- `allmend daily` takes no `--as` (as `note new`), prints the path, `--json` adds `created` and
  `change`. The full guide's command table gained its row.
- Mod+Shift+D is free in the app and CodeMirror's keymaps (checked; the keymap test pins no two
  shortcuts share a chord).
- The row is a button with a calendar icon, always shown while a vault is open (the tree's filter
  doesn't hide it: it is an action, not a note).
- The pattern that names no note is reported by its field (`daily_note`) and worded by the app;
  any other failure says the error's reason.

**Step 4, Bookmarks (2026-11-30).** Built as §3.5 and §Q13–§Q15 (a): `ops::bookmarks` (the
note's lines and the three edits), `Session::bookmarks` and the ops `bookmark`, `unbookmark`,
`move_bookmark`, config `bookmarks`, `LinkTo::File`; the app's section and menu items
(`app/src/shell/notes/bookmarks.tsx`), "Bookmark this search" and "Bookmark it"; spec R-3.3.99,
R-3.6.105, R-3.3.4, R-3.10.38, R-3.6.1, R-3.6.55; decision
2026-11-30-template-tasks-are-left-out-of-the-index-s-derived-tables-an. Conventions:
- A bookmark is a list item (`-`, `*`, `+`, a number) that is not a task and holds a link; nested
  items count too. A web link written into the note by hand is listed (it opens in the browser),
  but `bookmark` takes only notes, headings and files.
- The section sits below "Today's note" and above "Recent"; with several vaults each vault's
  bookmarks are listed under its name; "Edit bookmarks" opens the first vault's note that has any.
- A heading bookmark opens its note (at the top, not the heading's line).
- Moving: "Move up"/"Move down" in the row's "…", Mod+Shift+Up/Down on a focused bookmark (focus
  follows it), and drag onto another bookmark (it goes before that one).
- "Bookmark this search" is a second button beside "Save as view" on the search page.
- The one field's command reads "Bookmark this note", and "Remove bookmark" once it is.

**Step 5, Templates (2026-11-30).** Built as §3.1 and §Q1–§Q5 (a): `vault_core::format::template`
(`expand_template`, `template_body`, `template_tasks`, `strip_ids`), the index's template flag,
lint, `Session::templates`/`template_text`, `CreateNote.template`, `AddTasksFromTemplate`,
`SetDailyTemplate` and the daily template in `daily_note_text`, config `templates` and
`daily_template`, `allmend note new --template` and `allmend templates`; the app's picker and
entry points (`app/src/shell/notes/templates.tsx`, "/" Template); spec R-3.1.75, R-3.1.76,
R-3.10.39, R-3.6.104, R-3.3.98, R-3.3.69, R-3.10.15; the agent guide (version 17). Conventions:
- Any note can be given as a template; `templates()` lists only the templates folder's.
- "Add tasks from template…" is on the Inbox's and a project's task list (the places with one
  target); Today, Upcoming and views have none.
- "/" Template is the "/" menu's last item, so no earlier item moves.
- The copies of a template's tasks get no `@id`.
- A template without tasks is `invalid` with field `template`, which the app words itself.

**Step 6, Note embeds (2026-11-30).** Built as §3.3 and §Q9–§Q11 (a): `Session::embed`
(`crates/vault-core/src/session/embeds.rs`), `core_embed` and the WASM `embed`, the app's
`noteEmbed` spec and widget, `ReadOnlyNote` out of `NotePrint` (`app/src/shell/print/ReadOnlyNote.tsx`,
the task-list print in `TaskListPrint.tsx`), print; spec R-3.10.40, R-3.6.106, R-3.6.36, R-3.6.52;
01 "Links", 06 "Notes"; the full guide's link table; decision
2026-11-30-note-embeds-are-resolved-whole-by-the-core-in-one-call-and-d. Conventions:
- The core answers the whole tree in one call (nested embeds, their links' states, the parse), so
  the app parses nothing and print waits for one answer per embed.
- One call draws at most 50 notes (in reading order, itself included); past that an embed is its
  plain link chip. Depth 3 and 300 lines alone left the total unbounded.
- The section's heading line is left out of its text (the header names it); blank lines at either
  end of the text are left out.
- "Show the rest in the note" opens the note at its first line not shown; on paper a cut embed
  ends with "…".
- Links in an embed are chips that open on a plain click (nothing there is edited); a cut embed
  (cycle, too deep) is its note's chip with the reason as its mark.
- The editor widget takes no editor events but hover, so the header of an embed written in the
  open note shows the preview card; nested headers don't (their links are written elsewhere).
- Benchmarks: the core resolves 50 embeds of 300-line notes within 50 ms in all (about 7 ms in a
  release build), each far inside a frame; a note with 50 embeds keeps its specs and decorations
  within one frame (about 1 ms in the test DOM).

**Step 7, Tabs and split view (2026-11-30).** Built as §3.7 and §Q19–§Q26 (a): the layout model
(`app/src/shell/layout/layout.ts`), its store and the address (`useLayout.tsx`), the panes, strips
and divider (`Workspace.tsx`), one document per note (`app/src/shell/editor/sharedNote.ts`), print
per pane (`printing.ts`), the shortcuts (`keymap.ts`), the tree's and the one field's ways to open
a tab or a pane; spec R-3.6.107 to R-3.6.111, R-3.6.2, R-3.6.3, R-3.6.52, R-3.6.54; 06
"Information architecture", "Mobile specifics", "Desktop specifics"; decisions
2026-11-30-the-tab-layout-is-per-device-ui-state-in-local-storage,
2026-11-30-one-document-per-note-the-editors-of-a-note-share-its-versio,
2026-11-30-back-and-forward-retrace-the-window-s-steps-across-tabs. Conventions:
- Back and Forward retrace the window's steps across tabs (a tab switch is a step), not a history
  per tab: one browser history serves all tabs (the decision says why). This replaces §3.7's
  "Back and forward move within the active tab".
- On phones the second pane is kept, not closed into a tab: only the active pane's shown tab is
  drawn, both panes' tabs are listed in the one field, and a wider window shows the split again.
- Manual activation in the strip (arrows move the focus, Enter or Space shows): showing a note tab
  mounts an editor, too heavy to do on every arrow press. The close button is for the pointer;
  Delete and Mod+W close from the keyboard; a middle click on a tab closes it.
- The strip shows in both panes as soon as two tabs are open anywhere, so each pane's tab can be
  dragged to the other. Dropping onto the other pane's strip moves a tab there; tabs are not
  reordered by dragging within a strip.
- No overflow menu past 12 tabs (§Q25's "with an overflow menu"): the strip scrolls sideways; the
  one field's commands and Ctrl+Tab reach every tab.
- Mod+click opens the new tab shown (browsers open it in the background); a plain click stays in
  the shown tab. "Open in new tab" and "Open to the side" are in the notes tree's menu for notes
  and viewable files; the link card got no menu of its own (Mod+click on a chip still follows the
  link in the shown tab, R-3.6.13).
- Mod+\ with one pane splits by showing the shown place again beside (the same note twice is one
  document); "Duplicate tab" opens the shown place in a new tab.
- Page-wide Mod+F and the one field's Attach act on the active pane's note only.
- Each pane's page heading has its own id (`section-title`, `section-title-2`), so each section is
  named by its own heading.
- F6 and Shift+F6 cycle the sidebar's shown tab, the left pane and the right pane.
- A layout of one tab is not restored: the app opens on Today (or the address's place) as R-3.6.2
  always had it; two or more tabs come back as left.
- A tab remembers its note's cursor line when its editor closes (only for the place it was left
  at) and reopens there; the active tab's line at a restart is the one it had when last left.
- **Open question for the owner:** on macOS, Tauri's default app menu (tauri 2.12.7,
  `Menu::default`) has "Close Window" on Cmd+W, and a native menu's key takes it before the page,
  so Cmd+W closes the window there, not the tab. Giving it to the tab means a menu of our own
  without that item (or with a "Close Tab" item that tells the page), which changes what Cmd+W does
  for the window: user-visible, so not changed here. Ctrl+W on Linux and Windows has no menu.
  Answered 2026-12-01 ("Command+W: agreed") and built the same day: the app's own macOS menu
  (docs/decisions/2026-12-01-on-macos-cmd-w-closes-the-active-tab-and-the-window-only-whe.md, R-3.6.107).
- Found while building: the find bar read its words once, when the editor was made, so a note
  opened before the language's catalogue had loaded kept an English bar; the words are now read
  when the bar is shown (regression test in findPanel.test.tsx).

**Review fixes (2026-12-01).** Three review findings in `vault-core`: a new or moved-to-the-end
bookmark counts the last bookmark's indentation in columns (a tab to the next multiple of four),
so tab-indented lines under it stay with it; `unbookmark` and `move_bookmark` carry the bookmark's
`link` and refuse (`invalid`, field `link`) a line that holds another bookmark now (the app sends
each item's link); a template variable that is a top-level frontmatter key's whole value is quoted
when YAML would not read it back as written. Spec R-3.3.99 and R-3.1.76, the last two assumed
(2026-12-01, not confirmed) pending the owner's answers to the review questions.
