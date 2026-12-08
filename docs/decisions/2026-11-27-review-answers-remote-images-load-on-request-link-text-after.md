---
title: 'Review answers: remote images load on request, link text after the bar, completions stamped in UTC, added lines take the note''s ending'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.1", "3.2", "3.4", "3.6"] # the docs/SPEC.md section(s)
tests: ["app/src-tauri/src/remote.rs", "app/src-tauri/tests/core_bridge.rs: r_3_6_36", "app/src/platform/tauri.test.ts: R-3.6.36", "app/src/shell/attachments/Attachments.test.tsx: R-3.6.36", "app/src/shell/attachments/attach.test.ts: where added files' links go", "app/src/shell/editor/attachments.test.tsx", "app/src/csp.test.ts", "app/src/test/e2e/attachments.e2e.ts", "crates/vault-core/src/format/inline.rs: r_3_1_23", "crates/vault-core/src/format/tests.rs: r_3_1_23", "crates/vault-core/src/ops/tests.rs: r_3_1_23, r_3_1_46, r_3_1_51", "app/src/shell/editor/specs.test.ts", "app/src/shell/editor/formatting.test.ts", "crates/vault-core/src/session/tests/times.rs: r_3_1_46, r_3_2_25", "crates/vault-core/src/index/order.rs: r_3_2_25", "crates/vault-core/src/merge/tests.rs: r_3_4_5", "app/src/shell/tasks/ClosedChip.test.tsx", "crates/vault-core/src/format/line_endings.rs", "crates/vault-core/src/session/tests/line_endings.rs"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The agent's review questions of 2026-11-27 (remote images, `[[Note|text]]`, image width syntax,
elkjs, Mod+K in a note, how the product owner added the image that didn't render, completion
times, line endings of added lines), each with a recommendation. The product owner, 2026-11-27:
"All recommendations." Question 6 was answered separately: the image was a "png file, via attach
button" in the desktop AppImage.

## Decision

- **Remote images load on request (R-3.6.36, R-3.6.40).** `![alt](https://…)` still never loads
  on its own: the placeholder "Image from <host> (not loaded)" links to the image and, for an
  `https` address, has a "Load image from <host>" button. A click loads that image and shows it
  until the note is closed (kept by the open editor, so it survives the widget being drawn again);
  it is not remembered *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*. `http:` images get no button.
  - **Desktop:** the shell fetches the bytes (`fetch_remote_image`, app/src-tauri/src/remote.rs,
    with the workspace's `reqwest`, already in the build through vault-core's `http` feature):
    `https` only, every redirect on `https`, at most 5 redirects and 30 s, an `image/*` content
    type, at most 32 MiB. The bytes are shown from a `blob:` URL, so the desktop content security
    policy is unchanged (`img-src 'self' data: blob:`).
  - **Web:** a page can't fetch the bytes of most image hosts (they send no CORS headers), so the
    web policy's `img-src` gains `https:`, its one remote source, and the `<img>` of the address
    (no referrer) is inserted only after the click. The meta-tag policy also reaches the desktop
    build, where the shell's stricter policy applies on top of it.
  - The "(assumed …)" marker on the not-loaded placeholder is removed.
- **The attached PNG that didn't show (R-3.6.38).** Reproduced on web and desktop: "Attach file…"
  right after opening a note put the link at offset 0, joined to the title line
  (`![[attachments/x.png]]# Title`), with the cursor on that line, so the live preview showed the
  raw link. Now the links always stand on lines of their own (a blank cursor line becomes them;
  otherwise they go after the cursor's line; a cursor in the frontmatter puts them after it) and
  the cursor goes to the blank line after them, so the image shows at once. Paste and drop follow
  the same rule.
- **Link text after `|` (R-3.1.23).** In every wiki link (note, heading and task links, and
  embeds) the first `|` ends the target; the trimmed rest is the link's text: the editor shows it
  off the cursor's line, and in an embed it is the alt text. The core reports it as `text` with a
  `text_span`. Links resolve, backlink and lint by target; renames rewrite the target and keep the
  text; unwrapping a link with the toolbar keeps the text. The index cache version goes to 5.
- **No image width syntax.** `![[x.png|300]]` is an image with the alt text "300".
- **No elkjs (R-3.6.48).** Mermaid keeps the classic layout; the ELK layout is turned down, as
  elkjs is EPL-2.0 or GPL-3.0, neither on the licence allow list.
- **Mod+K in a note makes a link (R-3.6.3, R-3.6.50)**, the command palette elsewhere: confirmed.
- **Completions stamped in UTC (R-3.1.17, R-3.1.46, R-3.1.47, R-3.1.62, R-3.2.25, R-3.4.5).**
  Completing or cancelling from task views, quick actions, the editor's checkbox, the CLI and MCP
  writes `@done(YYYY-MM-DDTHH:MMZ)` / `@cancelled(…Z)`, the instant in UTC to the minute (MCP's
  `complete_task` with an explicit `date` writes that date). Rows carry `done_time` and
  `cancelled_time` (`HH:MM` on the viewer's clock); the app shows "Done today 17:52", "Done
  yesterday", "Done Fri 20 Nov 09:05" (cancelled likewise). Date-only values stay valid and read as
  that day. `sort: completed` orders by the viewer's local day, then by the instant within it,
  newest first, a day's date-only completions after its timed ones; `group: done` groups by the
  local day. A next instance counts from the completer's local completion date, also when the
  indexer or lint generates a missing one from a `@done` instant. The merge keeps the later of two
  completions, `Z` and offset values compared as instants, a date before the same date with a
  time. A tick typed by hand in the editor stays as typed.
- **Lines added to a CRLF note take the file's ending (R-3.1.4, R-3.1.41, R-3.1.57).** Every line
  the core adds ends in the note's dominant line ending: CRLF if most of its terminated lines end
  in CRLF, else LF; an empty or unterminated single-line note gets LF, one whose one line ends in
  CRLF gets CRLF. It applies to every operation that inserts lines (create_task, append_to_note,
  move, promote, the recurrence next instance, set_description, frontmatter fields, lint --fix)
  through `ops::adopt_line_endings`, which the session runs on every operation's result, and to the
  lines `write_note` adds (`format::keep_line_endings`). Replaced text keeps its terminators; a new
  note is LF. This supersedes the "lines the core adds end in LF" line of
  docs/decisions/2026-11-27-the-core-keeps-a-note-s-line-endings-when-a-whole-lf-text-is.md.

## Alternatives turned down

- Remote images: loading them always (privacy: every opening tells the host), or never; a web
  fetch of the bytes (blocked by CORS on most hosts); a proxy through `mimirbased` (none is
  connected to the web build, and it would make the server fetch arbitrary URLs); widening the
  desktop policy with `https:` (the shell can fetch instead); remembering the choice per note or
  host (not asked for; the product owner's recommendation was "until the note is closed").
- The attach bug: showing the image under the raw link while the cursor is on its line (two
  renderings of one line; the cursor still sat glued to the title); keeping the link at the cursor
  inside a line of text (it joins the text, as the title line showed).
- Link text: keeping `|` as part of a link's target (`[[Note|alias]]` didn't resolve); treating
  `|N` as a width (the spec has no size syntax).
- ELK: shipping elkjs under EPL-2.0 or GPL-3.0.
- Completion time: writing the local time with an offset (the rule is UTC at rest, R-3.1.62);
  keeping date-only stamps (the "Done" list could not order a day's completions); counting the next
  instance from the UTC date (a task completed after midnight local time, before midnight UTC,
  would count from the day before).
- Line endings: per-op endings in each op (several copies of one rule); converting the terminators
  of replaced text too (an edit of a line keeps the one it had).

## Conventions taken during the build

- `fetch_remote_image` answers the media type, a line feed, then the bytes, so the webview's blob
  gets the type (an SVG shows only with its type).
- An image that fails to load reads "Couldn't load the image from <host>" with the button again.
- Within a day, `sort: completed` compares local times, which follow the instants except in a
  zone's repeated autumn hour.
- The closed chip on a task row replaces the plain "cancelled" chip when the row has a date.
