---
title: The web app looks for a new version and restarts into it from a bar (web only)
status: building             # proposal | accepted | building | built | dropped
date: 2026-12-26
area: [web, ux]
decisions:
  - docs/decisions/2026-12-26-the-web-app-looks-for-a-new-version-itself-and-restarts-into.md
---

## Request (verbatim)

"How do I refresh the app on a machine that already has it installed as as webapp? iOS in
particular." Then: "Ok, can we do something similar to todoist, where the webapp, and webapp only,
checks for the latest version, and allows us to refresh in app?" and "Should also be webapp only, as
the desktop app will check once a day, and mobile apps should likely use app store update
mechanism (I think?)" (product owner, 2026-12-26)

## Summary

The web app looks for a new build at its start, whenever it becomes visible again and hourly; once
one is downloaded, a bar that can't be closed offers Restart, which saves every editor and reloads
every open page into the new version. Settings → Updates shows the version and Check now.

## 1. Current state

R-3.12.13: a new build's worker installs beside the old one and takes over only once no page of the
app is open; the browser looks for it only at a start. A home-screen app on iOS is suspended, not
closed, when the user leaves it, so it can run an old build for days, and the app shows no version.

## 3. Design

As in the decision. The page's side (`app/src/pwa/`): after registering, it calls the
registration's `update()` on `visibilitychange` to visible and every 60 minutes while visible; a
worker that reaches `installed` while the page has a controller is a new version ready (one waiting
already at the start counts too). Restart: `saveOpenEditors()` (app/src/shell/editor/openEditor.ts);
then a message to the waiting worker, which calls `skipWaiting()`; its `activate` removes the old
caches and claims the pages; each page, on `controllerchange`, saves its editors and reloads (a page
whose save fails keeps its text, as R-3.6.168's restart does, and stays). The build is the precache
version's first 7 characters, asked of the active worker by message (the page's bundle can't hold
its own digest). Nothing of this runs in the desktop shell or a development server (no worker).

## 5. Tests and verification

Unit tests for the worker's message, the page's checks (a fake registration and clock) and its
restart (save first; a failed save stops it), the bar and Settings → Updates on the web; an e2e test
on the web projects that serves a copy of the build, changes it, finds the new version from
Check now and from coming back to the page, restarts from the bar and sees the new build in
Settings, with a second tab reloading too.

## 6. Build steps

1. docs/tasks/web-app-updates/01: the whole feature (spec R-3.12.17, worker, page, bar, Settings,
   twelve catalogues, tests).

## Q. Questions for the user

Answered before the proposal was written (2026-12-26): the notice is a bar that can't be closed;
other pages restart with it; checks at the start, on return and hourly; Settings shows the version
with Check now.
