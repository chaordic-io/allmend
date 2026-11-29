---
title: Notifications — reminders, due and overdue, work assigned or waiting on you; desktop, web and mobile
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-28
area: [ux, server]
decisions: []                # written when built
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. The spec and `docs/decisions/` are updated in the build steps.

## Request (verbatim)

"How about notifications (both desktop, web and both), if we have overdue tasks, or if new tasks get
created and assigned to us, but not made by us - do we have a way of dealing with this?" Then:
"Let's do it after sync. Email digest is out of scope, just desktop, mobile and web browser."
(product owner, 2026-11-28)

## Summary

- **Today:** `@remind` is stored, edited and moved with recurring tasks, but nothing fires; 06 has a
  two-line note ("Notifications (in-app, plus push later) …", "Reminders are local notifications
  computed from the on-device index"). No code.
- **Events, all derived from the files and history** (nothing new is stored in vault files):
  reminders (`@remind` reached); due and overdue (a daily digest at a set time, and at the due time
  for timed tasks); work assigned to you by someone else (history's actor is not you: an agent or,
  after sync, another person); waiting on you (a decision task blocking an agent's work; a task
  you're assigned to changed or completed by someone else; a blocker of yours done).
- **Who "you" are:** the account (after sync), plus the names that count as you in `@assign`
  (per device) *(convention)*.
- **Channels:** an in-app notification centre (a bell with unread count and history; a click opens
  the task) everywhere; desktop OS notifications (Tauri's notification plugin); the browser's
  notifications, with Web Push through the server so they arrive with the tab closed; mobile local
  notifications for reminders and due times (computed on the device) and push through the server.
  No email (out of scope).
- **Across devices:** the server keeps each notification's read state, so reading it on one device
  marks it read on the others, and push is sent once per device *(convention)*.
- **Agents:** the same events feed "waking up on events" (docs/proposals/agent-collaboration.md
  step 6), so an agent waiting on a decision is told as a person is.
- **Settings:** each kind on or off per vault, the digest time, quiet hours, the names that count
  as you.
- **When:** after app sync (it builds on the server's events and push). About 2–2.5 days.

## Q. Questions for the user (answered: as recommended)

1. **On by default:** (a) reminders, "assigned to you by someone else" and "waiting on your
   decision" on; the due/overdue digest on at 09:00; changes to your tasks off *(recommended)*;
   (b) everything on; (c) everything off.
2. **Desktop running in the background** (tray, start at login), so notifications arrive with the
   window closed: (a) offered, off by default *(recommended)*; (b) on by default; (c) not offered.
3. **Mobile push provider:** (a) APNs and FCM directly from `allmend-server` *(recommended: no third
   party)*; (b) a push service.

## Q-a. Answers

After app sync; no email digest; desktop, mobile and the web browser (product owner, 2026-11-28,
quoted above); "Otherwise, as recommended.": §Q1 (a) reminders, assigned-by-someone-else and
waiting-on-your-decision on, the due/overdue digest on at 09:00, changes to your tasks off; §Q2 (a)
background running offered, off by default; §Q3 (a) APNs and FCM directly from `allmend-server`.

## Built
