---
title: The vault menu: open recent, open or make a vault from the sidebar
status: building             # proposal | accepted | building | built | dropped
date: 2026-12-03
area: [ux]
decisions: [2026-12-03-the-vault-menu-open-recent-open-folder-ask-before-making-a-v.md]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> owner's call. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"One more refinement: in the navbar, where we have the vault name, it would be nice to somehow be
able to "open recent", as well as switch to another via a file dialogue (which can be a folder we
make a vault)." (product owner, 2026-12-03)

## Summary

- The vault name at the sidebar's top (R-3.6.1) becomes a menu button, the way most desktop apps
  put "Open Recent" under their name.
- The menu holds:
  - the open vaults, with the one in view checked;
  - **Open recent**: up to 10 vaults closed on this device, each with its path, and "Clear recent";
  - **Open folder…**: the native folder dialog;
  - **Close this vault**.
- Opening a folder that is not a vault asks first: "Make “<folder>” a vault? Allmend adds a
  `.allmend` folder, an `AGENTS.md` and an `Inbox.md`." Today such a folder becomes a vault
  without asking (R-3.6.28).
- Recent vaults are kept per device, in the app's config folder next to `mounts.json`, never in a
  vault (R-3.6.33). A recent vault that can't be reached is shown dimmed with "Can't be reached";
  it is never made a vault.
- §Q1 decides whether choosing a vault switches to it (one vault in view) or adds it (several open,
  as the app works today).
- The macOS File menu gets the same "Open Recent" submenu *(convention: the platform's place for it)*.
- **Effort:** about 3 h.

## Purpose fit

SPEC §0: a vault is a folder the person owns. Getting to another one quickly, or making one from
any folder, serves people who keep separate vaults (work, personal, a client). No non-goal is
touched.

## 1. Current state

- The desktop app can have several vaults open at once and remembers them in `mounts.json`, in the
  order they were opened. Closing a vault forgets it (R-3.6.33).
- Lists span "All vaults" or one vault (R-3.6.30, R-3.6.31).
- "Open folder" is in the one field (R-3.6.54) and Settings. It walks up to an enclosing vault, or
  makes the folder a vault without asking (R-3.6.28).
- The sidebar shows the product's and the vault's names as plain text (R-3.6.1). There is no
  "recent" list.
- The shell only opens folders it got from the user (R-3.6.34). A recent vault qualifies, since
  the user opened it before. A path the webview sends must still be one the shell itself has
  recorded.

## 2. Design

- **The button:** "<vault name> ▾". With several open, it reads "All vaults" or the vault in view,
  following the place's scope. It uses the WAI-ARIA menu button pattern, as the sidebar's projects
  filter does (decision 2026-11-28-the-sidebar-s-projects-filter-is-a-menu-button).
- **Recent:**
  - `recent.json` in the app's config folder lists the last 10 closed vaults (path, name, when
    closed), newest first. Closing a vault adds it, opening it removes it, and "Clear recent"
    empties the list.
  - The shell, not the webview, owns the list, so a recent path counts as user-given (R-3.6.34).
- **Open folder…:**
  - The native dialog, then the existing walk up to an enclosing vault (R-3.6.28).
  - If none is found, the confirmation above. Cancel leaves the folder untouched.
  - In the one field and in Settings, "Open folder" asks the same way *(convention: one rule
    everywhere)*.
- **Web:** the web build has no folder dialog for a recent list (R-3.6.29). The menu shows the
  vault in storage and "Open a folder" (the browser's picker), without Open recent.
- **Keyboard:** Mod+Shift+O opens the menu *(convention; checked against existing shortcuts in the
  build)*. The menu's entries are also commands in the one field ("Open recent: <name>").

## 3. Tests

- Core/shell: `recent.json` round trip, limit 10, a closed vault added, an opened one removed.
  A webview path not in `mounts.json` or `recent.json` is refused (R-3.6.34).
- e2e (desktop):
  - close a vault, then reopen it from Open recent;
  - Open folder on an empty folder asks, and Cancel leaves it empty;
  - confirming makes it a vault;
  - a recent vault whose folder was removed shows "Can't be reached" and isn't recreated.
- 12 locales.

## 4. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Spec; `recent.json` in the shell, the confirm-before-making rule | 1 h |
| 2 | The menu button, Open recent, Open folder…, Close; macOS File → Open Recent; commands | 1.5 h |
| 3 | e2e, 12 locales, review | 0.5 h |

## Q. Questions for the user

1. **Choosing a vault from the menu.** (a) *(recommended)* It is added to the open vaults and comes
   into view (lists show it), as the app works today; "All vaults" stays one click away. (b) It
   replaces the vault in view: one vault open at a time, like Obsidian's vault switcher (a change
   to how the app works, R-3.6.33). (c) Ask each time: "Open alongside" or "Switch".
2. **Making a vault from a plain folder.** (a) *(recommended)* Always ask first, in the menu, the one
   field and Settings. (b) Ask only from the menu; elsewhere as today. (c) Never ask, as today.
3. **When.** (a) *(recommended)* Before 0.1.0, with the other refinements. (b) After 0.1.0.

## Q-a. Answers

Not answered yet. Built on the recommended option of each, marked `(assumed 2026-12-03, not
confirmed)` in SPEC R-3.6.149: Q1 (a), Q2 (a), Q3 (a).

## Built

<!-- Conventions taken during the build, so they can be revisited. -->

Built in step 12g (2026-12-03), SPEC R-3.6.149, decision
2026-12-03-the-vault-menu-open-recent-open-folder-ask-before-making-a-v.

- The menu button (`app/src/shell/VaultMenu.tsx`), Mod+Shift+O, the open vaults (choosing one
  shows its notes tree), Open recent with Clear recent, Open folder… (and "Keep a vault in this
  browser" on the web), Close “<name>”.
- `recent.json` in the shell (`app/src-tauri/src/core.rs`: `recent_in`, `open_recent`,
  `clear_recent`, `folder_kind`), at most 10, newest first; closing adds, any open removes.
- The question before a plain folder becomes a vault, from the menu, the one field, Settings and
  the no-vault screen (`useVaultState`, `MakeVaultDialog`).
- macOS File → Open Recent and Clear Menu (`app/src-tauri/src/menu.rs`), rebuilt when the list
  changes.
- The one field's "Open recent vault: <name>" and "Clear recent vaults".
- Conventions: with several vaults open the button names the vault the route names, else "All
  vaults", and Close is offered only for a vault in view (replaced 2026-12-07: the chosen vault is
  the app's, "All vaults" is a choice of its own, and with it chosen each open vault can be
  closed; decision 2026-12-07-the-vault-chosen-in-the-vault-menu-applies-to-every-view-and); a debug build's folder dialog answers
  with `ALLMEND_TEST_PICKED_FOLDER` for the e2e journeys.
