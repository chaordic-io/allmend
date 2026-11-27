---
title: 'Attachments in the app: inline images, PDF previews with pdf.js, files added by paste, drop or picker'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests: ["app/src/shell/attachments/Attachments.test.tsx", "app/src/shell/attachments/files.test.ts", "app/src/shell/attachments/attach.test.ts", "app/src/shell/attachments/pdf.test.ts", "app/src/shell/attachments/pdfOpen.test.ts", "app/src/shell/editor/attachments.test.tsx", "app/src/shell/tasks/TaskList.test.tsx: R-3.6.39", "app/src/csp.test.ts", "app/src/test/e2e/attachments.e2e.ts"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner asked "Do our notes and tasks support file attachments, including embedded images
and pdf previews?" (2026-11-27) and accepted the proposal docs/proposals/attachments.md: "I have
responded to all the open questions, all recommended here too." (2026-11-27). Every §Q took its
recommended answer; this decision records the app's half (steps 2 to 4 and the UI of step 5).

## Decision

- Embedded images show inline in the editor's live preview (R-3.6.36): an `<img>` of the file's
  bytes from a `blob:` URL, revoked when the widget goes; alt text the link text or the file name; at
  most the editor's width; no size syntax (§Q11 a); the raw embed on the cursor's line.
- PDFs (§Q4 a, §Q5 a) are a card with the first page, name and page count, drawn lazily; a click
  opens an in-app viewer with every page and "Open in system viewer" (desktop) or "Download" (web)
  (R-3.6.37). pdf.js (`pdfjs-dist`, Apache-2.0) draws them, bundled and served by the app, canvas
  only, WebAssembly off.
- Every other file is a card with icon, name and size; it opens in the system's app on desktop and
  downloads on the web (R-3.6.36).
- Files are added by paste, drop or "Attach file…" (toolbar, command palette); the core copies them
  (§Q1 a, §Q2 a, §Q3 a) and the returned link goes in at the cursor; a pasted screenshot gets a
  localised dated name; more than 32 MiB is refused before the core is asked (§Q7 a) (R-3.6.38).
- The task detail panel lists the task's attachments (§Q6 a) (R-3.6.39).
- Security (R-3.6.40): SVG only through `<img>` from `blob:`; the policies add `blob:` to `img-src`
  and nothing else; no `unsafe-eval`; a pdf.js release with CVE-2024-4367 fixed and no eval in its
  bundles, pinned by tests.

## Alternatives turned down

- Base64 attachments inside the markdown; a separate attachment store outside the vault (proposal §4).
- The platform's built-in PDF viewer for previews: missing on Linux (WebKitGTK) and Android WebView;
  kept only as "Open in system viewer" (§4, §Q5 c).
- The whole PDF inline in the note (§Q5 b); a file card only (§Q5 c).
- Audio and video players (§Q4 b); images only (§Q4 c).
- A size syntax `![[x.png|300]]` (§Q11 b).
- An `@attach(path)` task token (§Q6 b).
- Always generated names, or asking each time (§Q2 b, c); a folder per note or next to the note (§Q1 b, c).
- Inlining an SVG's markup into the page (it would run its scripts).
- Turning on pdf.js's WebAssembly decoders: they need `wasm-unsafe-eval` in the desktop policy; the
  JavaScript fallbacks need nothing.

## Conventions taken during the build

- The pdf.js option `isEvalSupported: false` named in the proposal no longer exists: pdf.js 6
  removed the eval-based glyph compiler with it. The tests pin the absence of `eval`/`new Function`
  in the bundles instead.
- pdf.js's CMaps are not bundled (1.7 MB): a PDF with non-embedded CJK fonts may show its text with
  substitute glyphs. The standard fonts (816 kB) and the JPEG 2000 and JBIG2 decoders' JavaScript
  fallbacks are bundled under `pdfjs/`.
- Assumed and marked in the spec, not confirmed: the size units (steps of 1,024, kB/MB/GB); the
  missing-file text; which pasted files get the dated name and the name's form; several links one
  per line; images in the task panel open in the system's app; plain links to files open like
  cards; a refused `core_open_file` offers nothing else.
- `@napi-rs/canvas` (the native canvas pdf.js renders onto in Node) is an exact devDependency, since `app/src/shell/attachments/pdf.test.ts` imports it; it is also pdf.js's optional dependency, which npm then resolves to the same copy, so no `overrides` entry is needed (agent, 2026-11-27, review finding dependencies#1).
