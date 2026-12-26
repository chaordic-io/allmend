---
title: Open a vault locally or from a server everywhere; a project that doesn't exist is asked about
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-12-26
area: [ux, sync]
decisions:                   # the docs/decisions/ files this proposal led to
  - docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md
  - docs/decisions/2026-12-26-every-way-in-to-a-vault-offers-open-from-server-or-sign-in-t.md
  - docs/decisions/2026-12-26-a-web-new-vault-is-set-up-as-every-new-vault-and-a-server-va.md
  - docs/decisions/2026-12-26-invites-are-made-in-settings-people-beside-a-vault-s-members.md
  - docs/decisions/2026-12-26-print-is-prepared-on-the-intent-to-print-not-kept-ready-all-.md
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"On iOS, only "Keep a vault in this browser" is available, even signed in. Also a few minor issues:
on an iphone 16 pro max, the notes view is marginaly too wide, has too zoom out. Also, top goes into
slightly blurry part when bookmarked on home screen (no address bar).

Finally, creating a task into a project that does not exist, puts it irrevocably into "inbox", while
being tagged with a project that does not exist, rather than asking whether to create a new
top-level project with the new name (should ask if there is no existing project, and if the answer
is "no", dont tag the task." (product owner, 2026-12-26)

"Oh, I can "upload to server" with a new vault, but it is non-obvious, I should be able to open a
local vault (on desktop/mobile app) OR on server (all platforms, if signed in, otherwise offer "sign
in to server")." (product owner, 2026-12-26)

"I created an account on the server. So logged in, But I should be able to create a vault from the
browser, same as desktop." (product owner, 2026-12-26)

"It's weird, once I zoomed out, I can no longer reproduce the issue with the sizing. Yes to all"
(product owner, 2026-12-26, answering §Q1 to §Q4 below)

"How/where can I invite someone?" and, told it is the server's API only for now (the app-sync §Q11
answer put invites in the app later), with an Invite… button in Settings → Vaults offered: "Can
we add the invite as well to this batch?" (product owner, 2026-12-26; task 06)

"One more thing: "Print" and "Save as PDF" does not work on iPad." and "print/pdf works in browser
after warning. on homescreen app, not so much" (product owner, 2026-12-26). Asked: Print straight
away where possible ("Print straight away where possible"); the home-screen app: an own PDF export
later, as its own proposal, and until then a message that offers Safari ("Own PDF export, later";
task 07).

## Summary

- Wherever a vault is opened (the start page, the vault menu, Settings → Vaults), three ways in:
  **Open folder…** where a folder can be picked (desktop; Chromium on the web), **Open from
  server…** on every platform when signed in, or **Sign in to a server** in its place when not, and
  on the web **Keep a vault in this browser** as before.
- **Open from server…** gains **New vault…**: a name, and an empty vault is made on the server and
  opened (desktop: in an empty folder picked; web: in the browser's own storage).
- A project that doesn't exist is never written silently. In the app every route that would set
  one asks "Create project “Name”?": Yes makes a top-level project and files the task there; No
  saves the task without a project. The project picker gains **No project** and **Create “typed”**.
  The CLI and MCP refuse an unknown project (`not_found`) as `create_task`'s `project` already does.
- Text fields are at least 16 px on touch screens, so iOS no longer zooms in on a tap and stays
  zoomed in a home-screen app (the "too wide" and, likely, the top under the status bar).
- Effort: four build steps, about a day of agent work; the order is the table in §6.

## Assumptions

None open: the owner answered the four the trace raised (§Q-a, 2026-12-26).

## Purpose fit

Section 0: the local desktop app is the MVP, and teams share vaults through a server. Making the
server's vaults as easy to open as a folder, from every device, is the step from "it syncs" to "I use
it on my phone". A task that disappears into the Inbox with a project that doesn't exist breaks the
first promise, that tasks are where you put them.

## 1. Current state

- The start page's empty state offers **Open folder…** where a folder can be picked and **Keep a
  vault in this browser** (`app/src/shell/Shell.tsx:470-505`); the vault menu the same
  (`app/src/shell/VaultMenu.tsx:88-94`). **Open from server…** is only in Settings → Vaults
  (`app/src/shell/views/SettingsView.tsx:96-101`, `app/src/shell/settings/VaultSync.tsx:96`).
  Nothing creates an empty vault on a server; Upload sends an open vault (`AccountsApi.upload`,
  `app/src/platform/accounts.ts:226`; the server's `POST /vaults`).
- Unknown projects (traced 2026-12-26): only `Target::Project` (`ops/create.rs:168`) and triage
  (`ops/relocate.rs:135`) check a project key. A typed `@project(x)` in capture, the add rows, the
  editor, CLI `edit --project`, MCP `update_task` and `create_task` `fields` writes any value
  (`ops/create.rs:262-285`, `session/write.rs:858-886`). The token wins over the file the task is
  in, so the task has no project and shows in the Inbox (`index/project.rs:54-56`). The app shows
  it only in the editor, as a normal project chip (`app/src/shell/editor/chips.ts:33`); the project
  picker has no "No project" and no "Create" (`app/src/shell/tasks/TaskDialogs.tsx:160-213`), and
  a title edit keeps tokens (`ops/task.rs:135-160`), so it can't be undone in the app.
- Touch: 14 px inputs in Settings and elsewhere (`app/src/styles.css`); iOS Safari zooms on focus
  of a field under 16 px and a standalone web app has no gesture back but a pinch. The phone top
  bar already pads `env(safe-area-inset-top)` (`styles.css:3903`).

## 3. Design

- **Ways in** *(owner, §Q1)*: one component, `VaultOpeners`, used by the empty state, the vault
  menu and Settings → Vaults, so the three never differ. Its **Sign in to a server** opens the
  existing `SignInDialog`; on the web the server is the one that serves the app.
- **New vault** *(owner, §Q2)*: in the Open from server dialog, a **New vault…** choice with a
  name field. The app creates an empty vault locally (desktop: an empty folder picked, as Open
  from server; web: a new folder of the browser's own storage) and uploads it under that name with
  the existing Upload, then it is open and syncing. *(convention: no new server endpoint; the
  upload already creates the server vault.)*
- **Unknown projects** *(owner, §Q3)*: the core reports an unknown project in the capture preview
  (as it reports a new `#Name`), and the capture save takes the answer: create the project, or drop
  the token. Every app route asks with one dialog, "Create project “Name”?" with **Create
  project** and **Don't add a project**. The project picker gets **No project** and, for text
  that matches nothing, **Create “text”** (a top-level project). The MCP and CLI field routes
  refuse an unknown project with `not_found` naming the field; an agent creates the project first
  (§Q7). In the note editor the question comes when the cursor leaves a line with an unknown
  `@project(x)` (§Q6); No removes the token. A project made from a token asks its name, prefilled
  with the token's value, and keeps that value as its key so the token matches (§Q8).
- **Touch fields** *(owner, §Q4)*: under `(pointer: coarse)`, `input`, `textarea`, `select` and
  the editor's content are at least 16 px. The top under the status bar is re-checked on the
  iPhone after this (A111), as it most likely came from the zoom.

## 4. Options considered

- New vault as a server endpoint making an empty vault, then Open from server: two round trips
  and a server change for what Upload of an empty vault already does. Turned down.
- Asking in the note editor as one types: interrupts writing. Turned down for asking when the
  cursor leaves the line (§Q6). A marked chip with Create / Remove was the other option offered.
- On touch screens, a tap on the highlighted words only placing the cursor: offered, the owner
  keeps "Keep as text" on every device (§Q9).
- Disabling zoom (`maximum-scale=1`): takes pinch zoom from people who need it (accessibility).
  Turned down.

## 5. Tests and verification

- Vitest: `VaultOpeners` on desktop, web signed in, web signed out, no server; New vault on both
  platforms; the create-project question, both answers, from capture, the add rows and the
  picker; the editor chip's two actions; the 16 px rule (a computed-style check).
- vault-core: capture with an unknown `@project(x)` (preview reports it; save creates or drops);
  `update_task` refusing an unknown project; property: no capture save writes a project token
  that resolves to no project.
- vault-mcp and vault-cli: the refusals.
- E2E web and desktop: start page → Open from server → New vault → a task captured → it syncs.
- On the owner's iPhone: no zoom after tapping fields; the top bar clear of the status bar (A111).
- On a real iPad (task 07), before release: Print and Save as PDF in Safari open the print
  dialog from the tap, without "blocked for automatic printing"; a print tapped before it was
  ready shows "Ready to print", whose Print opens the dialog; in the home-screen app the bar says
  it can't print, and Open in Safari opens the same page in Safari (or a Safari view that can
  print), where the print works.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Core, MCP, CLI: unknown project in capture preview and save; field routes refuse | 2 h |
| 2 | App: the create-project question in capture and add rows, the picker's No project / Create, the editor chip | 3 h |
| 3 | App: `VaultOpeners` everywhere, Sign in to a server, New vault on the server | 3 h |
| 4 | Touch fields at least 16 px | 30 min |

## Q. Questions for the user

1. **Ways in:** Open folder where possible, Open from server or Sign in to a server everywhere,
   Keep a vault in this browser on the web. *(recommended)*
2. **New vault… in Open from server.** *(recommended)*
3. **An unknown project asks; Yes creates a top-level project and files the task, No leaves it
   without a project, on every route.** *(recommended)*
4. **The iPhone layout:** screenshots, or the 16 px fix and a re-check.
5. **A typed `@project(key)` naming an existing project files the task in it, as `#Name` does.**
   *(recommended)* Or: as now.
6. **The note editor and an unknown `@project(x)`:** (a) a marked chip with Create / Remove
   *(recommended)*, (b) ask when the cursor leaves the line.
7. **Agents and the CLI:** (a) refuse with `not_found` *(recommended)*, (b) create it silently.
8. **A project made from a token:** (a) ask its name, prefilled with the value *(recommended)*,
   (b) the value as it is.
9. **A tap on the highlighted words on a touch screen:** (a) only places the cursor
   *(recommended)*, (b) as now, keeps them as text.

## Q-a. Answers

"Yes to all" (product owner, 2026-12-26). §Q4: the zoom no longer reproduced once zoomed out,
which fits iOS's zoom on focus; the fix is built and re-checked on the iPhone.

The trace's four, and the touch tap (product owner, 2026-12-26):
- §Q5: "See my last comment, I wrote as #ProjectName, and it never queried to create a project,
  and when i created a matching project, it was not associated with it." and "I wrote it as
  #projectname in the input." Asked which route: "I tried both. Neither had effect." (adding a
  task and editing one). Reproduced 2026-12-26: adding with `#projectname` works in Chromium and
  WebKit on a vault kept in the browser; a synced vault is checked by
  `app/src/test/e2e/captureNewProject.e2e.ts`. Editing a task keeps `#Name` as a tag
  (`TaskList.tsx:591` → `set_title`): it asks as capture does from now on.
- §Q6: (b) "Ask on leaving the line".
- §Q7: (a) refuse.
- §Q8: (a) ask, prefilled.
- §Q9: (b) "Keep as now".

After tasks 01 and 02 (product owner, 2026-12-26):
- After Sign in to a server on the start page, Open from server opens right away ("Open it right
  away").
- A desktop New vault: the local vault keeps its folder's name; the typed name names the server
  vault ("Folder name locally").
- The start page's text names opening from the server too ("Reword it").
- A web New vault is set up as the desktop's is (starters, translated statuses, its name): the
  owner's "same as desktop" settles task 02's question 1 (task 05).
- No in a project list's own Add task row keeps the task in that list's project ("Stay in this
  list's project").
- Reported on the web: a vault opened from the server shows as "Vault", and Open from server
  doesn't know it is open (task 05, a bug with a regression test).
- After task 05: Upload under a typed name renames the vault itself at once ("Rename at once");
  a viewer sees the vault's own name; a second copy of a server vault on the desktop stays
  allowed (product owner, 2026-12-26).
- After task 03: No project on a task whose project is its folder moves it to the Inbox; on a
  subtask with its parent's project it is refused and says why; the question keeps Cancel beside
  its two answers; a name a done or archived project has offers nothing extra in the picker
  (product owner, 2026-12-26).

## Built

Conventions taken by the builders (technical, rare cases; revisit here):
- `@project(Website)` when the project's key is `web`: unknown (tokens name keys, as the index
  reads them); creating it then fails as the name is taken.
- A title edit with several new `#Name`s: the first is the project, the others stay tags.
- `fields.project` given by a title or folder name is accepted and written as the key, as
  `create_task`'s `project` argument already is.
- Several typed `@project(...)` in one capture: the first decides.
- "Getting the print ready…" shows at once, with Cancel, before "Ready to print" (task 07).
- Invites: the API is keyed by the open vault, as `people(vault)` is; Invite… shows for the
  server's live owner role; the dialog shows the link, not the bare token (task 06).

