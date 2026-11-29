---
title: Web clipper (browser extension, and the same actions for agents)
status: proposal             # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [ux, mcp]
decisions: []                # the docs/decisions/ files this proposal led to
---

> A placeholder so the idea is kept: phase 4 or later, not scheduled. It is filled in (design, options,
> tests, build steps) when it is picked up. The questions in §Q are the user's call.

## Request (verbatim)

"Another phase 4 or later thing: a browser plug-in that can clip either an entire web-page to a note,
create a task from/for the page, or create a task + clip the contents of the page. This is not
immediately urgent, but something to keep in mind. Probably interacts directly with a sync server. And
we should probably let agents do the same thing (so agents should also have ways of doing the same
actions in a structured way)." (product owner, 2026-11-27)

## Summary (first sketch)

- A browser extension with three actions on the current page:
  - **clip the page to a note** (readable content as markdown, with the source URL and the date);
  - **make a task for the page** (title, link, optional due date and project through the capture
    grammar);
  - **both:** a task whose description links the clipped note.
- It talks to `allmend-server`, signed in like any client, and writes through the server's API, so it works
  with no desktop app running.
- Agents get the same actions as structured MCP tools, for example `clip_page` and `create_task`
  with a source link. The agent passes the content it already has, so the server never fetches
  arbitrary URLs: no SSRF.
- Images in a clip become attachments (docs/proposals/attachments.md).

## Q. Questions for the user (to settle when it is picked up)

1. Which browsers first (Chrome/Edge/Brave, Firefox, Safari)?
2. Where do clips go by default: one `clips/` folder, the Inbox, or a picked note or project?
3. Full page or the readable article only (with a choice per clip)? Keep images (as attachments)?
4. Also offline or without a server (talk to the local desktop app), or server only?
5. Highlights or a selection only, as well as the whole page?

## Q-a. Answers

"Browsers: Chrome + Firefox. Clips by default: should be able to define a path with auto-suggest,
otherwise perhaps a default folder for the web clipper. Readable article, but if in doubt, whole page.
Needs sync server. Selection and highlights is a good idea, if we only want a section. Clips should
also download any images and media and link it as true as possible to the original content."
(product owner, 2026-11-27)

1. Chrome (and Chromium browsers through the same extension) and Firefox.
2. A path chosen per clip, with auto-suggest of the vault's folders and notes; when none is chosen,
   a default clipper folder (its name to settle; `clips/` as a first suggestion).
3. The readable article; when extraction is unsure (no article found or too little of the page
   kept), the whole page. Images and media are downloaded as attachments and linked in place, laid
   out as close to the original as markdown allows.
4. Server only (the extension talks to `allmend-server`).
5. Selection and highlights as well as the whole page, to clip only a section.

Business model (docs/proposals/business-model.md, answered 2026-11-27): the clipper is open source, free
with a self-hosted server, and part of the subscription on the hosted service.

Still open for when it is picked up: large media (video, audio) against the 32 MiB per-file limit
(skip and link the original, or a lower or higher limit); and how "unsure" is measured.

## Built
