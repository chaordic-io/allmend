# How we work in this project

The generic way of working (the request loop, verification, delegation, parallel sessions, the review
loop, keeping the handover files small, reporting) comes from the discipline plugin:
/discipline:working in Claude Code, or `discipline doc working`. This file holds what is specific to
this project.

## Git

- Commits (product owner, 2026-11-29): the main session commits on main at verified points (a test
  build whose review loop, gate, both e2e suites, smoke and AppImage passed), as `Wille Faler
  <wfaler@chaordic.io>` (`git -c user.name=… -c user.email=… commit`), message without any attribution
  line; never with a red gate; never branches; pushes only when the product owner says so (2026-11-30:
  push `main` at the step-7 handover, before moving the session to another computer). Sub-agents never
  commit. Small fixes are batched into the next verified point, not committed one by one
  (product owner, 2026-12-11; .agents/USER.md).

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
- A file-picker stub in e2e must fire `change` on a later task (`setTimeout(…, 0)`), as a real dialog
  does: fired inside `input.click()`, it runs the input's `onChange` from the render before the
  handler's state change, and the app looks broken (2026-11-29, Add file… journey).
- OPFS: a `File` snapshot taken just before another writer replaces the file can read with
  NotFoundError (WebKit, sometimes Chromium) or NotReadableError (Chromium), though the file exists.
  Readers retry both and look the file up again (`DirectoryStorage.read`, the e2e vault helper).
- A desktop e2e probe that fails with "stale element reference" is a driver bug, not an app bug: the
  element was re-rendered between find and use. The desktop driver finds it again and retries
  (drivers.ts, drivers.test.ts; 2026-11-29). Likewise a journey reading state right after one poll
  passes may catch an intermediate step the spec allows (R-3.10.25 rewrites links, then renames):
  poll for each expected end state.
- A journey launched below 768 px finds no sidebar navigation: it is in the closed drawer
  (R-3.6.11), and the locator finds only visible elements. The fixture's `ready` waits for the
  drawer's menu button there instead (fixtures.ts; 2026-11-29, the 390 px row-click journey). A
  journey older than a step that adds a dialog to an action (the Outcome dialog on a blocker's tick,
  R-3.6.71) waits forever on that action's write: answer the dialog, citing the spec.
- Gates slow or tests time out under load: look for orphaned test binaries first
  (`ps -eo pid,ppid,etime,time,cmd --sort=-time`, PPID 1 under target/). A `core_bridge` test binary
  from a crashed session had spun for two days (12 CPU-hours) on 2026-11-29 and slowed every gate.
- `npx tsc --noEmit` in `app/` checks nothing: the root tsconfig has `"files": []` and only project
  references. Use `npx tsc -b` (what the gate runs); 2026-11-30, a missing field in test fixtures
  passed `--noEmit` and failed at runtime.
- The AppImage check created no files on a second run with the same folder (2026-11-30): the first
  run had remembered the folder in `~/.config/app.allmend/mounts.json`, and R-3.6.33 never
  re-initialises a remembered folder. Run checks with a fresh `XDG_CONFIG_HOME` and folder.
- A change of a control's role or name (a title field made a combobox, links made chips named
  "Note: …") breaks e2e specs that select by role and name. A delegated agent said the specs
  needed no change, and 11 e2e runs failed (2026-11-30). Grep `test/e2e` for the old role and name
  in the same change, and run the affected e2e journeys before calling it done.
