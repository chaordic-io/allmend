---
title: LikeC4 diagrams in notes
status: proposal             # proposal | accepted | building | built | dropped
date: 2026-12-01
area: [ux, notes]
decisions: []                # the docs/decisions/ files this proposal leads to (step 0)
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"how difficult would it be to support editing of LikeC4 and Mermaid in code mode, and rendering in
preview/graphical mode (with code editing if clicked into)?" (product owner, 2026-11-27), then "yes"
to Mermaid in that round, LikeC4 as a later step
(docs/decisions/2026-11-27-a-formatting-toolbar-styling-on-every-edit-and-lists-that-co.md, "Trigger").
Later decisions placed LikeC4 after friendlier linking and the notes round
(docs/decisions/2026-11-30-linking-is-made-friendlier-chips-a-preview-card-one-picker-a.md,
docs/decisions/2026-11-30-first-release-adds-templates-a-daily-note-button-note-embeds.md,
docs/decisions/2026-11-29-procedures-move-below-version-history-one-test-build-with-a-.md); it is
row 7 of the queue at 8 h (.agents/work/main.md).

## Summary

- **A ```` ```likec4 ```` fence works like a ```` ```mermaid ```` fence.** Off the cursor it shows the
  drawn diagram; with the cursor in it, or after a click on the diagram, the code shows for editing,
  highlighted. Errors show the code and the parser's message with its line. Source mode shows code.
- **The format does not change.** The core already parses every fenced block and hands the app its
  info string and code (R-3.1.8, `CodeBlock` in crates/vault-core/src/format/mod.rs:97). The LikeC4
  language is read by the renderer in the app, as Mermaid's is. The format is the fence, not the
  language inside it, so "one implementation of the format" holds (§3.1).
- **The renderer is the real decision (§Q1).** LikeC4's own layout needs Graphviz, which is
  EPL-2.0 (compiled into `@hpcc-js/wasm-graphviz`, which npm labels Apache-2.0). EPL-2.0 is the
  licence the product owner turned down for Mermaid's ELK layout on 2026-11-27. LikeC4's layout also
  ships the IBM Plex Sans font (SIL OFL 1.1) inside an MIT-labelled package, and needs
  `wasm-unsafe-eval` in the desktop policy.
- **Recommended (§Q1 (a)): LikeC4 reads the model; Mermaid draws it.** The app parses the fence with
  LikeC4's own language services (MIT), computes each view (which elements and relationships it
  shows), converts the view to a Mermaid flowchart and draws it through the existing Mermaid
  pipeline: same `<img>` from a `blob:` URL, same strict settings, same CSP, no Graphviz, no WASM, no
  font. The diagram takes LikeC4's colours, containers, relationship labels and line styles. It does
  not take LikeC4's layout, card look (description and technology lines) or icons.
- **Each fence is one self-contained model** (specification, model and views together, §Q3). It
  shows one view at a time, `index` first, with a view picker when it has more than one (§Q2). Print
  draws every view.
- **New dependency:** `@likec4/language-services` 1.61.1 (exact pin, MIT). About 90 packages, 82 of
  them new to the app's production tree. All are MIT, Apache-2.0, ISC or BSD except two Node-only
  helpers under BlueOak-1.0.0 (`isexe`, `lru-cache`), which `make app-licences` will reject until the
  owner allows that licence or they get pinned exceptions (§Q1). Loaded lazily, only when a note shows
  a LikeC4 block. The estimated chunk is 1.5–2.5 MB minified (0.4–0.7 MB gzipped) **(verify in
  step 1)**.
- **Effort: about 7 h** for the recommended option, in 5 steps, verification included. That is under
  the queue's 8 h. LikeC4's own look with our own layout (§4 (b), under §Q1 (b)) costs about
  11 h. LikeC4's own Graphviz layout (§4 (c), also under §Q1 (b)) costs about 10 h plus the
  licence and policy changes.
- **Queue:** row 7, unchanged.

## Assumptions

None beyond the questions in §Q. Each recommended answer will be built as an assumption, marked
`(assumed 2026-12-01, not confirmed)` in the spec, unless the owner answers first (the standing rule
in .agents/work/main.md). The licence point in §Q1 is not one an agent may settle alone (CLAUDE.md:
"The user decides anything … legal"). If §Q1 is unanswered when step 1 starts, the build takes the
option that adds no new licence: (a) with the two BlueOak packages left out of the shipped chunk and
pinned as "never ships" exceptions. If they can't be left out, LikeC4 waits for the owner.

## Purpose fit

Section 0 of docs/SPEC.md: notes people and agents both read and write as plain files. Architecture
notes are a natural use of a linked notebook. LikeC4 is a text format, so an agent can write and
change a model as easily as a person, and the diagram is never a binary blob in the vault. This
continues the Mermaid work the owner asked for (R-3.6.48). No non-goal is touched. The note stays
plain markdown, readable in any editor, with the model as text inside a fence.

## 1. Current state

What exists (the tree on 2026-12-01):

- **The core's code blocks.** `CodeBlock` (crates/vault-core/src/format/mod.rs:97) carries `fenced`,
  the `info` string, lines, `span`, `content_span` and `code` (the code as CommonMark reads it,
  container prefixes removed, R-3.1.64). Blocks are collected at mod.rs:1051. Nothing inside a fence
  is a task, token, link or tag (R-3.1.8, docs/SPEC.md:156), so LikeC4's own `#tag` syntax and
  `->` arrows inside a fence never become Allmend tags or links. The core has no Mermaid-specific
  code: Mermaid is recognised entirely in the app.
- **Which blocks are diagrams.** `isMermaid` (app/src/shell/editor/diagramSpecs.ts:12) checks the
  info string's first word. `diagramSpecs` (diagramSpecs.ts:17) emits one `diagram` spec per block
  (replacing whole lines) plus highlighting marks from `mermaidTokens`
  (app/src/shell/editor/mermaidTokens.ts).
- **The widget.** `DiagramWidget` (app/src/shell/editor/livePreview.ts:219) draws the block off the
  cursor's lines. A mousedown puts the cursor in the block, where the code shows for editing. `eq`
  compares the code, so a diagram is redrawn only when its code changes. Placed at livePreview.ts:683.
  The editor passes `renderDiagram` hooks with labels from the catalogues
  (app/src/shell/editor/NoteEditor.tsx:704; `diagram.image`, `diagram.failed`,
  `diagram.elkUnavailable` in app/src/i18n/locales/en-US.json:199).
- **Drawing.** app/src/shell/editor/diagram.ts: Mermaid is a lazy `import("mermaid")` (diagram.ts:43),
  configured with `securityLevel: "strict"`, SVG labels only, the `dagre` layout and locked keys
  (`mermaidConfig`, diagram.ts:59; `SECURE_KEYS`, diagram.ts:41). Renders run one at a time
  (diagram.ts:78). Each diagram is drawn hidden in the page so text is measured in `DIAGRAM_FONT`
  (diagram.ts:38). Mermaid's inline styles are applied through the CSSOM while it draws and written
  back into the SVG text afterwards (app/src/shell/editor/diagramStyles.ts;
  docs/decisions/2026-11-27-mermaid-s-inline-styles-go-through-the-cssom-while-it-draws-.md). The
  result is shown as an `<img>` from a revoked-on-cleanup `blob:` URL (`mountDiagram`,
  diagram.ts:141). The diagram is redrawn when the theme changes. An error shows the code and "This
  diagram can't be drawn:" with the library's message, never a blank block. The image's alt text is
  just "Diagram".
- **ELK precedent.** Mermaid's optional ELK layout (elkjs, EPL-2.0 or GPL-3.0) is replaced by a stub
  through a Vite alias (app/vite.config.ts:74–79, app/src/shell/editor/elkStub.ts). The licence
  check carries a pinned "never ships" exception with a guard on that alias
  (app/scripts/licences.ts:25–33). The owner turned ELK down for its licence
  (docs/decisions/2026-11-27-review-answers-remote-images-load-on-request-link-text-after.md:51).
- **Print.** app/src/shell/print/layout.ts:14 and :35 turn a `diagram` spec into a print block.
  `Diagram` (app/src/shell/print/ReadOnlyNote.tsx:71) mounts the same `mountDiagram`, always light on
  paper. Printing waits for diagrams (app/src/shell/print/printing.ts:94, R-3.6.52).
- **The language picker and "/" menu.** A fenced block's picker lists the highlighted languages,
  Mermaid and plain text (livePreview.ts:345; `CODE_LANGUAGES` in
  app/src/shell/editor/codeHighlight.ts:137). "/" → Diagram inserts an empty Mermaid fence
  (app/src/shell/editor/slashMenu.ts:72, R-3.6.99).
- **Policies.** Web: a `<meta>` CSP added to the built page (app/vite.config.ts:11–28) with
  `script-src 'self' 'wasm-unsafe-eval'` (for the web core's WASM), `style-src 'self'`,
  `font-src 'self'`, `img-src 'self' data: blob: https:`. Desktop: app/src-tauri/tauri.conf.json:24–35
  has `script-src 'self'` and **no** `wasm-unsafe-eval` (the desktop core is native; pdf.js was set
  up to need no WASM so this policy could stay, app/vite.config.ts:39–41). Both are pinned exactly
  by app/src/csp.test.ts:15–36. One worker exists already (pdf.js, app/src/shell/attachments/pdf.ts:60).
- **Licences.** `make app-licences` (Makefile:95) runs app/scripts/licences.ts. It checks every
  production package in the lockfiles against deny.toml's allow list (deny.toml:13–22: MIT,
  Apache-2.0, BSD-2/3, ISC, Unicode-3.0, Zlib, CDLA-Permissive-2.0, CC0-1.0, BSL-1.0, MPL-2.0). It
  reads the licence each package declares. It cannot see licences of code compiled or embedded
  inside a package (Graphviz in a WASM file, a font in a JS string).
- **How the last renderer was vetted.** KaTeX
  (docs/decisions/2026-11-30-katex-becomes-a-direct-dependency-drawing-formulas-as-mathml.md): exact
  pin, licence in the allow list, lazy chunk, an output mode chosen so no stylesheet or font ships
  and the CSP stays unchanged (OFL font data was one reason given), options that turn off anything
  that loads or runs, DOM nodes rather than HTML strings, and a supply-chain note in the decision.
- **Spec.** R-3.6.48 (docs/SPEC.md:2513) ends "LikeC4 is a later step". R-3.6.53 (docs/SPEC.md:2603)
  defines the code block, picker and highlighting. docs/spec/06-ux.md:277: "LikeC4 follows later."
- **Missing:** anything that recognises `likec4`, parses LikeC4, or draws it.

`discipline decisions search likec4` finds only the queue placements. Nothing about LikeC4 was turned
down before. `discipline decisions search diagram` finds the decisions cited above.

## 2. Requirements and sources

Third-party facts were checked on 2026-12-01 against the npm registry (`npm view`), the published
package files (`npm pack` into a scratch folder, read, not installed), a lockfile-only resolution
(`npm install --package-lock-only --ignore-scripts` in an empty scratch folder), the GitHub API and
likec4.dev / graphviz.org. "Checked" means against that primary source. Everything else is **(verify)**.

**LikeC4.**
- A DSL for C4-style architecture models: a `specification` (element kinds, relationship kinds,
  tags), a `model` (elements, nesting, relationships) and `views` (which parts of the model a diagram
  shows, with `include`/`exclude` predicates). It also has dynamic and deployment views.
  https://likec4.dev/dsl/intro/. Element kinds must be declared in `specification`
  (https://likec4.dev/dsl/specification/, checked). If no view is defined, a view `index` is
  generated with the top-level elements, and `index` is the view shown when none is named
  (https://likec4.dev/dsl/views/, checked).
- Repository github.com/likec4/likec4, MIT, 6,193 stars, last push 2026-11-30, not archived
  (GitHub API, checked). One maintainer does most of the work: `davydkov` has 4,401 commits, the
  next human contributor 202. The only npm maintainer is the same person (checked). 147 releases of
  `likec4` since 2023-09-21. Roughly monthly minor releases: 1.58.0 on 2026-06-05 through 1.61.1 on
  2026-11-23 (checked). This is healthy activity with a bus factor of one.

**Packages** (all at 1.61.1 unless noted; sizes are npm's unpacked size; checked):

| Package | Licence | Unpacked | What it is | Fit |
|---|---|---|---|---|
| `likec4` | MIT | 12.7 MB | CLI + Vite plugin + React app; **depends on `playwright` 1.64.1, `vite`, `chokidar`, `@mantine/core`, `react` 19.3.1 (exact)** | No: a build tool, not a runtime library |
| `@likec4/language-services` | MIT | 36 KB | `fromSource`/`fromSources` (browser entry), `computedModel()`, `layoutedModel()`, `diagrams()` | **Yes**, the parse entry point |
| `@likec4/language-server` | MIT | 1.4 MB | The Langium grammar, validation, model builder; browser entry | Pulled by the above |
| `@likec4/core` | MIT | 1.2 MB | Model types, view computation, `LikeC4Styles` colours | Pulled by the above |
| `@likec4/layouts` | MIT | 0.77 MB | Graphviz layout via `@hpcc-js/wasm-graphviz`; text measured with `fontkit` and **IBM Plex Sans embedded as base64** (dist/graphviz/text-metrics/fonts.generated.mjs, 139 KB) | Pulled by the above, imported statically |
| `@likec4/generators` | MIT | 0.76 MB | `generateMermaid(viewModel)`, D2, PlantUML, DrawIO | Pulled by the above |
| `@likec4/diagram` | MIT | 3.0 MB | The interactive React viewer (xyflow, Mantine, xstate, motion, Panda CSS) | No (§4) |
| `@hpcc-js/wasm-graphviz` | Apache-2.0 (1.29.2) | 2.2 MB | Graphviz compiled to WASM, inlined in an 815 KB JS file (632 KB gzipped: the WASM is already compressed) | Only for §4 (c) |

- **Transitive weight** (lockfile-only resolution, checked): `@likec4/language-services` resolves
  to 90 packages besides React. 8 of them are already in the app's production tree at the same
  version, including `chevrotain` 13.2.0, which Mermaid's parser uses too. That leaves 82 new
  packages. Licences: MIT 77, Apache-2.0 8, ISC 2, BSD-3-Clause 1, `MIT AND Zlib` (pako) 1,
  `MIT OR CC0-1.0` (type-fest) 1, both of which the checker accepts. The rest:
  **BlueOak-1.0.0 for `isexe` 3.1.5 and `lru-cache` 11.5.4**, which the allow list lacks, and
  `khroma` 2.1.0 (no declared licence, already a pinned exception).
  `@likec4/diagram` alone resolves to 262 packages (222 new), with BlueOak-1.0.0, MIT-0, 0BSD and
  CC-BY-4.0 (`caniuse-lite`) outside the allow list.
- **Node-only code in the browser path** (read from the published files, checked):
  `@likec4/language-server`'s `module.mjs` imports the whole LSP feature set and the Graphviz layouter
  statically. `views/ConfigurableLayouter.mjs` imports `which` (Node, BlueOak via `isexe`). Whether a
  bundler drops these from a browser chunk is unknown **(verify in step 1)**.
- **Logging** (checked): the browser `fromSources` configures LogTape with a console sink at
  **debug level** on every call (`@likec4/language-services` dist/browser/index.mjs). Left as is,
  every parse would print debug lines to the console. That breaks the project's quiet-logs rule (E9)
  and the test helper that fails on unexpected logs. Step 1 must configure the logger silent, or use
  the lower-level `createLanguageServices` from `@likec4/language-server/browser` **(verify)**.
- **Graphviz licence:** "The current versions of the Graphviz software are now licensed … only under
  the Eclipse Public License" (https://graphviz.org/license/, checked: EPL-2.0).
  `@hpcc-js/wasm-graphviz` ships Graphviz compiled into its WASM but declares only Apache-2.0 and
  ships only the Apache licence file (checked). So `make app-licences` would pass it while it carries
  EPL-2.0 code. Whether EPL-2.0 code can ship inside an AGPL-3.0-or-later app (the publishing pass's
  licence, .agents/work/main.md row 12) depends on a Secondary Licenses notice in Graphviz's
  distribution **(verify; a question for the owner, not an agent)**.
- **IBM Plex Sans** is under the SIL Open Font License 1.1 (https://github.com/IBM/plex, **verify**).
  OFL allows bundling with software but requires the copyright notice and licence to go with it
  **(verify)**. The font data sits inside `@likec4/layouts`, labelled MIT.
- **`wasm-unsafe-eval`:** CSP Level 3 keyword that allows WebAssembly compilation and nothing else
  (no JavaScript `eval`) (https://www.w3.org/TR/CSP3/#grammardef-wasm-unsafe-eval, **verify**).
  Needed by Graphviz WASM on the desktop. A dedicated worker loaded from a URL gets the policy
  delivered with its own script, not its creator's (CSP3 §"Initialize a global object's CSP list",
  **verify**). The design does not rely on that.
- **`@likec4/diagram` and the CSP** (checked in its published files): it renders in a shadow root and
  injects `<style>` elements (with an optional nonce) and generated per-tag stylesheets
  (dist/shadowroot/ShadowRoot.mjs, dist/context/TagStylesContext.mjs). By default it injects a font
  stylesheet that loads IBM Plex Sans from `https://cdn.jsdelivr.net/fontsource/…@latest`
  (dist/styles-font.css). It renders element descriptions as HTML through `dangerouslySetInnerHTML`
  (dist/base-primitives/Markdown.mjs). Its stylesheets total 438 KB (dist/styles.css). It declares
  `react` and `react-dom` 19.3.1 as exact **dependencies**, not peers, so any app React bump forces
  a duplicate React or a lockstep LikeC4 bump.
- **Mermaid as the drawing target:** flowchart `subgraph`s for containers, `classDef` for fill,
  stroke and text colour, `linkStyle` for edge colour and dashes, `-.->` for dotted lines, and
  `@{ shape: … }` node shapes (cylinder, disk, doc, horizontal-cylinder, rounded, trap-t), all in
  Mermaid 12 **(verify each against https://mermaid.js.org/syntax/flowchart.html)**. Markdown strings
  (`` "`…`" ``) render with SVG labels (`htmlLabels: false`) **(verify)**. `generateMermaid` maps
  `person` to `@{ icon: "fa:user" … }` (checked). That needs a registered Font Awesome icon pack,
  which the app doesn't ship **(verify what Mermaid draws without it)**.
- **Accessibility:** WCAG 2.2 SC 1.1.1 Non-text Content (a text alternative that serves the same
  purpose), SC 1.4.3 / 1.4.11 contrast (https://www.w3.org/TR/WCAG22/, **verify**).

## 3. Design

### 3.1 The format and the core (no change)

- A LikeC4 block is a fenced code block whose info string's first word, as the core parses it, is
  `likec4` (exactly as `mermaid` for R-3.6.48; `firstWord` in codeHighlight.ts). The rest of the
  info string is ignored *(convention)*. `c4` is not an alias *(convention: one spelling, so an
  agent writes one thing; LikeC4's own file extensions `.c4`/`.likec4` are file names, not fence
  names)*.
- **vault-core changes nothing.** It already gives the app the block, its span, its info string and
  its code. Nothing inside the fence is a task, link or tag (R-3.1.8). Round trip, minimal writes and
  merges treat the block as text, as today.
- **Why this keeps "one implementation of the format".** That rule says only vault-core parses or
  writes *vault markdown*. The markdown here is the fence: where it starts and ends, its info string,
  and its code as CommonMark reads it inside lists and quotes. vault-core owns all of that, and the
  app never finds fences itself. The LikeC4 language inside is not vault markdown; it is the content
  of a code block, like JavaScript in a ```` ```js ```` block or Mermaid in a ```` ```mermaid ````
  block. A second LikeC4 parser in Rust would itself break "one implementation", of LikeC4: two
  parsers of the same language disagreeing about what a block means. The core never needs the
  model's meaning (no task, link, tag, query or lint reads it), so no Rust-side parse is proposed.
  If a later feature needs the model in the core (search over element names, links from elements to
  notes), that is its own proposal.
- **Agents** write the fence as text. The agent guide gains one line (step 4): "a ```` ```likec4 ````
  block is drawn as a LikeC4 diagram; one block is one self-contained model". MCP and CLI are
  unchanged.

### 3.2 Drawing (recommended renderer, §Q1 (a))

New module app/src/shell/editor/likec4.ts, beside diagram.ts:

1. **Load** `@likec4/language-services/browser` lazily, only when a note shows a LikeC4 block, in
   its own chunk (as Mermaid and KaTeX). The logger is configured silent before the first parse
   (§2, Logging). Failures are reported as results, never logged as errors (E9).
2. **Parse and compute:** `fromSource(code)`, then `computedModel()`: the views with their nodes
   and edges, no layout. Validation errors come back with ranges in the block's code. The widget
   shows "This diagram can't be drawn:" with "Line N: message" for each, up to 5, where N is the
   line in the note (the block's first code line + the range's line) *(convention)*.
3. **Convert** a computed view to Mermaid flowchart source with our own converter
   (app/src/shell/editor/likec4Mermaid.ts), modelled on `generateMermaid` (MIT, credited in the
   file). We own it because it carries user text into another language's source: every title,
   label and description is escaped by us and pinned by property tests (§5) *(convention)*.
   Mapping:
   - direction from the view's `autoLayout` (TB, BT, LR, RL);
   - a node with children becomes a `subgraph` titled with its title; leaves become nodes;
   - label: the title in bold, then the `technology` in brackets on a second line, if there is one
     *(convention; descriptions are left out to keep boxes compact; they go in the text alternative,
     §3.5)*;
   - shapes: rectangle → rectangle, `person` → rounded with a person glyph (👤) before the title
     (no icon pack, §2), `storage`/`cylinder` → cylinder, `queue` → horizontal cylinder, `document`
     → doc, `browser`/`mobile` → rounded, `bucket` → trapezoid, `component` → rectangle
     *(convention)*;
   - colours: each leaf's `classDef` fill, stroke and text from LikeC4's `LikeC4Styles` palette
     for its colour (the same values LikeC4 uses), edges' `linkStyle` stroke and dash from its
     relationship colour and line (solid, dashed, dotted);
   - relationship labels as edge labels; relationships into collapsed containers as LikeC4's
     computed view gives them.
4. **Draw** the source through `renderDiagram` (diagram.ts:101) unchanged: strict mode, SVG labels,
   dagre layout, the locked keys, the CSSOM style capture, `<img>` from a `blob:` URL. A converted
   diagram can't turn on anything Mermaid's own diagrams can't. The converter never writes
   `%%{init}%%` or frontmatter, and the locked keys would hold even if it did.
5. **Theme:** Mermaid's light or dark theme for the canvas, text and container frames, as today.
   Element fills keep LikeC4's palette in both themes. Their text colour is LikeC4's
   high-contrast colour for that fill, and step 4 checks 4.5:1 for every palette colour.
   Relationship line colours are checked for 3:1 against both backgrounds (SC 1.4.11). Any that
   fall short are darkened or lightened for that theme *(convention)*.

Not drawn (recommended answer): element icons (`icon aws:…`, `tech:…`, `https://…`). A remote icon is
never fetched, as remote images (R-3.6.36), and no icon set is shipped (§Q6). Element links and
`navigateTo` aren't clickable: the diagram is an image, as Mermaid's.

### 3.3 What a block shows (§Q2, §Q3)

- **One fence is one model** (§Q3 (a)): its `specification`, `model` and `views` together. Two
  LikeC4 fences in a note are two separate models.
- **One view at a time** (§Q2 (a)). With one view, the block shows it. With no view, it shows the
  generated `index` (LikeC4's rule, §2). With several, a row above the image holds a view picker
  (a `<select>` named "View", the views' titles, else their names) and the shown view's title. The
  default is `index` if it exists, else the first view in the file *(convention)*. The choice lasts
  while the note is open and is not written to the file. It is the drawing, not the content.
- A block with no elements shows its code and "This model has no elements yet."
- **Dynamic views** draw as their graph (steps as numbered edges, which the computed view gives).
  Sequence-diagram mode is not drawn **(verify what `computedModel` gives for dynamic views)**.
  **Deployment views** draw like element views.

### 3.4 Editing (as Mermaid, R-3.6.48)

- With the cursor on the block's lines, or after a click on the diagram or its picker row's empty
  part, the code shows for editing in place.
- **Highlighting** of LikeC4 keywords (`specification`, `model`, `views`, `view`, `dynamic`,
  `deployment`, `element`, `relationship`, `tag`, `include`, `exclude`, `style`, `extends`, `of`,
  `with`, `where`, `autoLayout`, `title`, `description`, `technology`, `color`, `shape`, `icon`,
  `link`, `navigateTo`), arrows (`->`, `-[kind]->`, `.kind`), strings, `#tags`, `{}` and comments,
  by a small tokenizer, app/src/shell/editor/likec4Tokens.ts, like mermaidTokens.ts *(convention: no
  Langium in the editor's hot path; the tokens are cosmetic, the parse in §3.2 is what counts)*.
- The language picker lists "LikeC4" after "Mermaid". "/" gets "LikeC4 diagram" (keywords:
  "likec4 c4 architecture diagram model"), which inserts an empty ```` ```likec4 ```` fence with the
  cursor inside, as "Diagram" does for Mermaid *(convention: no starter model is written into a
  note, so no English content lands in a German user's notes)*.

### 3.5 Accessibility (§Q4)

- The image's alt text is the view's title (or name): "LikeC4 view: Payments overview". The block
  is a `figure`.
- **Recommended (§Q4 (a)):** a text alternative built from the computed view, read by screen
  readers and hidden visually. It lists each element ("Customer, person: buys things"), with
  containers as nested lists, then each relationship ("Customer → Web shop: browses"). The image
  is `aria-describedby` that list. This is better than Mermaid's "Diagram" alt text, and possible
  only because we hold the model.
- The view picker is a native `<select>`, keyboard operable, labelled.

### 3.6 Print (R-3.6.52)

Print draws **every view** of each block, in file order, each under its title, light theme, through
the same converter and `mountDiagram` with `fixed: "light"` (ReadOnlyNote.tsx:71). Paper has no
picker, so nothing a reader could open is hidden *(convention)*. Print waits for LikeC4 blocks as
for diagrams (printing.ts:94). The print layout gets a `likec4` block kind beside `diagram`
(layout.ts:14).

### 3.7 Performance

- **Budgets** (pinned by tests in step 4; the numbers **verify in step 1's spike**). A 30-element,
  40-relationship model is parsed, computed and converted within 50 ms after the library is loaded,
  in the vitest timing harness (app/src/test/timing.ts), excluding Mermaid's drawing, which R-3.6.48
  already covers. The chunk loads only when a note shows a LikeC4 block: no note without one gets
  heavier, and the start-up bundle doesn't change (a test asserts the main chunk doesn't import it).
- Parsing happens when a block is drawn, not on each keystroke. While the cursor is in a block the
  code shows, and the widget redraws only when the code changes (`eq`, as DiagramWidget). Renders
  are queued one at a time, sharing Mermaid's queue.
- One language-services instance per render first. If step 1 measures instance creation over 100
  ms, one instance is kept and its single document replaced *(convention, verify the API)*.
- Main thread, as Mermaid. If step 1 measures a parse of the 30-element model over one frame
  budget (16 ms) on the timing harness, parse and convert move into a module worker served from
  `'self'` (as pdf.js's), which needs no CSP change *(convention)*.

### 3.8 Localisation

New catalogue keys, written natively for the 12 locales: the view picker's name, "LikeC4 view: {title}",
"This model has no elements yet.", "Line {n}: {message}" (LikeC4's message itself stays in English,
as Mermaid's does), the "/" item and keywords, the text alternative's patterns ("{title}, {kind}",
"{from} → {to}: {label}"). The picker's language name "LikeC4" is a product name and not translated.

### 3.9 Security

- No new execution surface: the model is parsed by a parser (Langium), not evaluated. The output is
  Mermaid source drawn under the existing strict settings and shown as an image.
- The licence check gains entries only as §Q1's answer says. `npm audit` covers the new packages
  with the rest. The decision records the supply-chain note (E6): one direct dependency, exact pin,
  82 new transitive packages, a single-maintainer project with monthly releases. Upgrades are
  reviewed like any dependency, with the round-trip and conversion property tests as the guard.
- The CSP stays exactly as pinned in app/src/csp.test.ts under §4 options (a) and (b).

## 4. Options considered

`discipline decisions search likec4` and `… diagram`: nothing about LikeC4 was turned down. Graphviz
(§4 (c)) runs into the reason the owner turned down elkjs (EPL-2.0 not on the allow list); it is
listed only as the owner's call.

- **Don't build it / defer (§Q1 (c)).** Costs nothing and adds no dependency. Users write C4 diagrams
  in Mermaid, which already ships them: Mermaid's `C4Context`/`C4Container` and `architecture-beta`
  diagrams are in the current build (their chunks are in app/dist). Trade-off: Mermaid's C4 is a
  drawing language, not a model. There is no `model`/`views` split and no "same element in several
  views", which is what LikeC4 is for. And the request was for LikeC4.
- **Highlighted code only.** LikeC4 blocks get syntax highlighting and no diagram. About 1 h. No
  dependency. Doesn't meet "rendering in preview/graphical mode". Kept as the fallback in every
  option: a block that can't be drawn shows highlighted code.
- **(a) LikeC4 parses, Mermaid draws (recommended).** About 7 h. One MIT dependency tree (90
  packages, 82 new), no CSP change, no WASM, no font. It reuses the hardened Mermaid pipeline, so
  security and theming are already pinned by tests. Trade-off: the diagram looks like a Mermaid
  flowchart in LikeC4's colours, laid out by dagre rather than Graphviz. It shows titles and
  technology, not LikeC4's card look with descriptions, and no icons. Because the format is the
  fence, moving to (b) or (c) later changes no note.
- **(b) LikeC4 parses, our own layout and painter in LikeC4's look.** Lay out the computed view with
  dagre (MIT; Mermaid already ships `dagre-d3-es` 7.0.14, which would become a declared pin as KaTeX
  did) and paint our own SVG: LikeC4's shapes (person, cylinder, queue, browser, mobile, …), cards
  with title, technology and description, LikeC4's arrowheads, measured in `DIAGRAM_FONT` in the
  page. Shown as `<img>` like Mermaid. About 11 h (+4 h: layout with nested containers, the painter
  with ~10 shapes and edge routing, its own property tests). The same dependency tree as (a), no
  CSP change. Closer to what LikeC4 users expect. The layout is ours, not LikeC4's, so a diagram
  won't match the one LikeC4's own tools draw.
- **(c) LikeC4's own layout (Graphviz WASM) and our painter.** About 10 h. The layout matches
  LikeC4's tools. Costs: EPL-2.0 code (Graphviz) shipped, against the reasoning of the elkjs
  decision; 632 KB gzipped more; IBM Plex Sans (OFL-1.1) shipped and needed for matching text, with
  its notice; `wasm-unsafe-eval` added to the desktop policy (app/src-tauri/tauri.conf.json, pinned by
  csp.test.ts); the two BlueOak packages. Only if the owner accepts the licences.
- **LikeC4's interactive React viewer (`@likec4/diagram`).** Pan, zoom, navigation between views,
  element details: the full LikeC4 experience. Turned down: it injects `<style>` elements and
  per-tag stylesheets, which `style-src 'self'` refuses (it would need `'unsafe-inline'` or a nonce
  the static web build can't mint). It loads its font from jsdelivr `@latest` unless told not to
  (a third-party request, E7). It renders descriptions as HTML. It brings 262 packages (222 new) with
  four licences outside the allow list, plus Graphviz via the layout. It pins React exactly as a
  dependency. It is a live React tree inside a CodeMirror widget, where every other drawn block is
  static.
- **LikeC4's Graphviz SVG output** (`GraphvizLayoter.svg`, in @likec4/layouts, checked). It saves
  the painter, but has (c)'s licence and policy costs, Graphviz's look rather than LikeC4's, and a
  relayout per theme. Turned down.
- **A LikeC4 parser in vault-core (Rust).** No Rust implementation exists. Writing one means a
  second LikeC4 grammar to keep in step with a monthly-releasing upstream, for no feature that
  needs it (§3.1). Turned down.
- **The `likec4` CLI package.** A build tool (Playwright, Vite, chokidar, a CLI). Not a runtime
  library. Turned down.
- **A model across several fences or notes (§Q3 (b), (c)).** LikeC4's strength is one model drawn
  as many views, and `fromSources` takes several sources (checked in its README). Several fences in
  one note as one model is cheap (+1 h), but it couples blocks: an error in one breaks the others,
  and deleting one silently changes another's diagram. A vault-wide model (all fences, or `.c4`
  files) needs indexing, invalidation across notes and a home for errors, which is a feature of its
  own. Left for later; the format doesn't block either.

## 5. Tests and verification

- **Unit (vitest):** `isLikeC4` (first word, case as `isMermaid`), the specs (`likec4` blocks get a
  `likec4` spec, Mermaid's unchanged), the converter (every shape, direction, nested containers,
  colours, line styles, labels with technology, relationships into containers, empty views),
  error mapping to note lines (top-level, inside a list, inside a quote), the default-view rule, the
  picker (one view: none; several: titles, keyboard), the text alternative, the "/" item and the
  language picker entry, theme redraw.
- **Property (fast-check):**
  - the converter, for any model of random elements, titles and labels (any Unicode, quotes,
    backticks, `%%`, `---`, `-->`, `end`, `subgraph`, `classDef`, newlines, `<script>`), produces
    Mermaid source in which every title appears only inside its own escaped label: no injected
    node, edge, directive or frontmatter. Checked by parsing the output with Mermaid's `parse` and
    comparing the node and edge sets;
  - for any LikeC4 source text (random and mutated valid models), the module returns a result or an
    error and never throws or logs;
  - the tokenizer covers the whole text and never throws, as mermaidTokens.
- **Real library, no mocks** (E5's spirit; the "real service" here is the library): the converter
  tests run the real `@likec4/language-services` on golden models taken from likec4.dev's
  examples (cited in the test). The drawing tests run real Mermaid through the app's module graph,
  as diagram.test.ts does.
- **Policy and licences:** csp.test.ts unchanged under (a)/(b). `make app-licences` with the
  exceptions or allow-list entry §Q1 decides. A bundle test asserts no `@hpcc-js/wasm-graphviz` and
  no `fonts.generated` in the built chunk under (a)/(b), as the elkjs guard does.
- **Logs:** the module's tests run with the log-capturing helper and fail on any console output
  (LikeC4's debug logging, §2).
- **Timing** (app/src/test/timing.ts): the §3.7 budget.
- **E2e (Playwright, desktop and web):** type a two-view model, leave the block, see the diagram, no
  `securitypolicyviolation` and no console error (as app/src/test/e2e/diagrams.e2e.ts); switch the
  view; click the diagram, the code shows; introduce an error, see "Line N: …"; switch theme,
  redrawn; print preview shows both views.
- **Screenshots:** both themes, phone width, a model with nested containers.
- **Verification:** the review loop on the touched units, `make check`, the e2e suites, by the main
  session.

## 6. Build steps

For the recommended option (§Q1 (a)). Option (b) adds a step "layout and painter" of about 4 h
between steps 2 and 3. Option (c) adds about 3 h plus the licence and policy changes.

| # | Step | Estimate |
|---|---|---|
| 0 | Decision (the §Q answers or assumptions; `@likec4/language-services` as a dependency with the supply-chain note), spec edits (R-3.6.48 extended or a new R-3.6.x for LikeC4; R-3.6.53 picker; R-3.6.99 "/" item; R-3.6.52 print; 06-ux "Mermaid diagrams" paragraph; the agent guide line), the work file; verify the §2 sources marked (verify) | 0.5 h |
| 1 | Spike, kept as the module's skeleton: add the pinned dependency; lazy chunk; Vite aliases stubbing `@hpcc-js/wasm-graphviz` and the font module if they're bundled (as elkStub); logger silent; licence exceptions or allow list per §Q1; measure chunk size, load and parse times on the timing harness; decide main thread vs worker (§3.7) | 1.5 h |
| 2 | likec4.ts and likec4Mermaid.ts: parse, compute, errors with note lines, the converter with colours and shapes; unit and property tests, golden models | 2 h |
| 3 | Editor: `likec4` specs and widget (reusing `mountDiagram`), view picker, tokenizer and highlighting, language picker entry, "/" item, theme redraw; tests | 1.5 h |
| 4 | Text alternative; print (every view); contrast check of the palette in both themes; i18n for 12 locales; timing and bundle tests; e2e journeys on desktop and web; screenshots; README and 06-ux claims; review loop on the touched units | 1.5 h |
|   | **Total** | **7 h** |

The queue's 8 h holds for (a). For (b) it would be about 11 h and for (c) about 10 h plus the owner's
licence decision. Both are materially more, because LikeC4 ships no static renderer that fits the
app's policy, so its look must be painted by us.

## Q. Questions for the user

Each recommended answer is built as an assumption unless answered first (.agents/work/main.md).

1. **How LikeC4 is drawn, given what each way costs in dependencies and licences.** Every option
   adds `@likec4/language-services` (MIT, exact pin, 82 new packages, a lazy chunk of about
   0.4–0.7 MB gzipped, a project mostly maintained by one person with monthly releases). Two of its
   Node-only packages are BlueOak-1.0.0 (a permissive licence not on the allow list).
   Options:
   (a) **LikeC4 reads the model; Mermaid draws it** in LikeC4's colours, with dagre's layout:
   titles and technology shown, no descriptions in the boxes, no icons. No CSP change, no WASM, no
   font. Graphviz is stubbed out as elkjs is. The BlueOak packages become pinned "never ships"
   exceptions if the bundle leaves them out, else BlueOak-1.0.0 joins the allow list. About 7 h
   *(recommended: the lightest real rendering, no new licence or policy, and the notes don't
   change if you want (b) later)*;
   (b) LikeC4's own look (cards with descriptions, LikeC4's shapes) drawn by our own painter,
   either with our own dagre layout (no CSP change, about 11 h) or with LikeC4's Graphviz layout,
   which ships Graphviz (EPL-2.0, the licence you turned down for ELK), the IBM Plex Sans font
   (OFL-1.1, with its notice) and 632 KB gzipped more, and adds `wasm-unsafe-eval` to the desktop
   policy (about 10 h). These are §4's options (b) and (c);
   (c) defer LikeC4 and use Mermaid's built-in C4 diagrams meanwhile.
2. **What a block with several views shows.** Options: (a) one view at a time with a view
   picker, `index` (else the first view) by default, the choice not saved; print shows every view
   *(recommended: compact on screen, nothing hidden on paper, no churn in the file)*; (b) every view
   stacked, each with its title; (c) the view named in the fence's info string
   (```` ```likec4 view=payments ````), so the choice is saved in the note and an agent can set it, with
   the picker writing it.
3. **How far a model reaches.** Options: (a) each fence is its own complete model *(recommended:
   simple, no block can break another, matches Mermaid)*; (b) all LikeC4 fences in one note form
   one model, each drawing its own views; (c) one model across the vault (all fences and `.c4` files).
   That is a later feature of its own.
4. **The text alternative.** Options: (a) a hidden list of the view's elements and relationships
   for screen readers, plus the view's title as alt text *(recommended: the model is at hand, and it
   meets WCAG 1.1.1 properly)*; (b) the same list, also visible on demand ("Show as text"); (c) the
   title only, as Mermaid's "Diagram".
5. **Can the diagram be explored?** Options: (a) a static image like Mermaid's, nothing clickable
   *(recommended: matches R-3.6.48, nothing runs)*; (b) a static image with pan and zoom for large
   views (about +1.5 h); (c) LikeC4's interactive viewer (turned down in §4 for its CSP and
   dependency cost; listed so the trade-off is yours).
6. **Element icons** (`icon aws:lambda`, `icon tech:react`, `icon https://…`). Options: (a) not
   drawn; the element draws without its icon *(recommended: LikeC4's icon set is 19 MB, and remote
   icons would need the remote-image consent flow)*; (b) remote `https:` icons load on request,
   like remote images (R-3.6.36), bundled sets still not drawn; (c) ship a small curated icon set
   later.

## Q-a. Answers

Parked for the owner (2026-12-01): §Q1 is not taken on the recommended answer. The recommended
build adds 82 npm packages from a project with essentially one maintainer, and two of them
(`isexe`, `lru-cache`) are BlueOak-1.0.0, outside deny.toml's allow-list; a licence exception is a
legal call and a large dependency is hard to undo (CLAUDE.md: the user decides legal and
hard-to-undo matters). Nothing is installed. The queue goes on with version history; LikeC4 is
built when the owner answers §Q1 (and with it §Q2 to §Q6, or "as recommended").

## Built

<!-- Conventions taken during the build, so they can be revisited. -->
