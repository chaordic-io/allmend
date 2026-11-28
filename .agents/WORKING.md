# How we work in this project

The generic way of working (the request loop, verification, delegation, parallel sessions, the review
loop, keeping the handover files small, reporting) comes from the discipline plugin:
/discipline:working in Claude Code, or `discipline doc working`. This file holds what is specific to
this project.

## Git

- The product owner commits, branches and pushes; agents leave work uncommitted, gated and described
  in the branch's work file, and say when nothing is running so the product owner can commit
  (chosen 2026-11-25).

## Lessons learned in this project

<!-- One bullet per lesson: the symptom, the cause, what to do instead. A lesson that would hold in any
project belongs in the plugin's way of working instead. -->
- e2e journeys written against an assumed layout fail: opening a note switches the sidebar to its
  Notes tab (`tabOfRoute`), so a journey that goes back to a task list calls `showTasks` first; and
  select a task row by clicking it, never by counting `j` presses (fixture rows change).
- Agents share one working tree: never `git stash`, `git checkout -- <file>`, `git reset` or anything
  that moves other people's uncommitted work, even briefly (a search sub-agent's stash/pop on
  2026-11-28 was clean, but the main session was editing at the time). Briefs say so.
- The e2e locator (app/src/test/e2e/locate.ts) knows only the ARIA roles journeys have needed; a new
  journey that waits "forever" for an element may be hitting a missing role rule (a search input is
  a searchbox, a named section a region), or two elements with the same name (it takes the first).
- The note editor is in a shadow root (app/src/shell/editor/shadow.ts): `document.querySelector` and
  `innerHTML` don't see CodeMirror, so a probe saying "the editor is empty" proves nothing; read
  through `.shadowRoot` (2026-11-28: a driver bug was first taken for a vanishing editor).
- Don't build bundles or run the gate while an agent is editing source: a separate CARGO_TARGET_DIR
  keeps build caches apart, not the source files (2026-11-28: bundles failed on a half-edited file).
