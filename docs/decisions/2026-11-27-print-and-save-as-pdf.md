---
title: 'Print and Save as PDF'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.3, R-3.6.52]
tests:
  - app/src/shell/print/print.test.tsx
  - app/src/shortcuts/keymap.test.ts
  - app/src/shell/editor/diagram.test.ts
  - app/src-tauri/tests/bridge.rs
  - app/src/test/e2e/print.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner: "Another thing for notes, and also task views: save as PDF, as well as Print
would be great." The proposed shape (menu items, palette, Mod+P, the system print dialog, a print
layout of its own) was accepted: "that sounds reasonable."

## Decision

- "Print…" and "Save as PDF…" in an open note's "…" menu (in its bar, beside the formatting
  toolbar), in the "…" menu of every task list a place shows, and in the command palette while one
  is shown; Mod+P prints it (left to the browser where nothing can be printed).
- Both open the system's print dialog: the browser's on the web; on the desktop the webview's
  `window.print()`, which Tauri routes to the native print operation on macOS (capability
  `core:webview:allow-print`, granted to the app's own pages only) and which WebKitGTK and WebView2
  answer with their own dialogs. Every one of them offers saving as PDF.
- The print is a print view of its own, mounted only while printing and never shown on screen: a
  header (name, vault, a list's status choice, "Printed" and the date in the user's date format),
  then the note as it reads in the normal view or the list as shown. A note's print is laid out
  from the same specs as the live preview (the core's parse, no markdown read in the UI), so it
  can't drift from what the editor shows, and it doesn't depend on CodeMirror rendering every line
  (CodeMirror draws only the lines near the viewport). A task list's print renders every row (the
  list on screen is virtual).
- The page's title is the print's while the dialog is open, so the PDF is named after the note or
  list.
- Page numbers: `@page` margin boxes ("Page 2 / 5") where the engine draws them (Chromium); the
  print dialogs' own headers and footers elsewhere.

## Alternatives turned down

- Printing the editor itself with print CSS: CodeMirror renders only the lines near the viewport
  (it renders all of them only for the browser's own `beforeprint`, briefly), the cursor's line
  shows raw markup, and embeds and diagrams drawn for lines off screen would load after the print
  was made.
- Tauri's `Webview::print()` through a command of our own: Tauri already maps `window.print()` to it
  where it is needed (macOS); one path for web and desktop is testable with the same stub.
- A CSS counter in a fixed footer as the page-number fallback: `counter(page)` only counts in page
  margin boxes, so a fixed element would print "0" on every page.

## Conventions taken during the build

- "Save as PDF…" opens the same dialog as "Print…": no web engine lets a page preselect PDF; a native
  print operation that preselects "Print to File"/"Microsoft Print to PDF" on Linux and Windows was
  not built (assumed 2026-11-27, confirmed by the owner 2026-12-08; R-3.6.52).
- Printing waits at most 10 seconds for images, diagrams and embedded task lists to load.
- Diagrams print in the light theme whatever the app's theme; colours print as shown
  (`print-color-adjust: exact`), with the light theme's tokens.
