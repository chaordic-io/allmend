---
title: The desktop app opens the enclosing vault, remembers its folders and opens only folders the user gave
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, platform]         # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.28, R-3.6.33, R-3.6.34, 06-ux "Desktop specifics"]
tests:
  - app/src-tauri/tests/core_bridge.rs r_3_6_28_a_folder_inside_a_vault_opens_that_vault
  - app/src-tauri/tests/core_bridge.rs r_3_6_28_a_folder_around_an_open_vault_is_refused
  - app/src-tauri/tests/core_bridge.rs r_3_6_33_mounted_folders_are_remembered_and_reopened
  - app/src-tauri/tests/core_bridge.rs r_3_6_34_the_webview_opens_only_folders_the_user_gave
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Three review questions about the desktop shell, each answered "Take the recommendation" by the
product owner on 2026-11-27:

- Q3, "Opening a folder inside an open vault (or above one) creates a nested vault": `Session::init`
  wrote `.vault/`, `AGENTS.md`, `Inbox.md` and `views/` into a subfolder of an open vault. Answer:
  open the enclosing vault (the nearest `.vault/` upwards, as the CLI does).
- Q4, "The desktop app forgets every mounted folder when it quits". Answer: remember mounted folders
  in the app's config dir (per device, never in the vault) and reopen them at start, dropping any
  that are gone.
- Q13, "core_open_vault mounts and initialises any path the webview sends". Answer: only folders the
  shell itself got from the user (dialog, command line, remembered mounts), refusing anything else
  with `invalid`.

## Decision

- `Vaults::open` resolves the folder to the nearest folder at or above it with a `.vault/` and opens
  that vault (the same one when it is open already). Only a folder in no vault is initialised.
- The open folders are written to `mounts.json` in the app's config folder (Tauri's
  `app_config_dir`) on every open and close, replaced in one step. At start the shell reopens them in
  order, before the command-line folder; a folder that is gone or has no `.vault/` any more is
  dropped and never initialised, and one that fails to open is dropped too.
- The shell keeps the set of folders the user gave it: the dialog's answer (`pick_vault_folder`
  grants it), the command-line folder and the remembered folders. `core_open_vault` refuses any
  other path with `invalid` before reading or writing anything.
- The desktop end-to-end driver gives the app a fresh config folder (`XDG_CONFIG_HOME`), so journeys
  never reopen each other's or the developer's folders.

## Alternatives turned down

- Q3: initialise a nested vault (old behaviour): two sessions index and write the same notes. Refuse
  with `invalid`: the user meant that vault; the CLI already resolves upwards.
- Q4: forget mounted folders on quit (old behaviour): the user had to pick the folder at every start.
- Q13: any path the webview sends (old behaviour): script in the webview could mount and initialise
  any folder. Merging picking and opening into one command: changes the UI's flow for no extra safety.

## Conventions taken during the build

- A plain folder that holds an open vault (opening `/Notes` while `/Notes/projects` is an open vault)
  is refused with `invalid` rather than made a vault around it. Not covered by the answers: recorded
  in R-3.6.28 as assumed 2026-11-27, confirmed by the owner 2026-12-08.
- A remembered folder whose `.vault/` was removed is dropped rather than made a vault again.
- An unreadable `mounts.json` is logged as a warning and treated as empty; a failed write is logged
  once at error level.
