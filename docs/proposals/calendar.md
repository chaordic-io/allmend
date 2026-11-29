---
title: Calendar view of tasks, then two-way calendar sync (Google, Microsoft)
status: proposal             # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [ux, queries]
decisions: []                # the docs/decisions/ files this proposal led to
---

> A placeholder so the idea is kept: on the backlog, not scheduled. It is filled in (design, options,
> tests, build steps) when it is picked up. The questions in §Q are the user's call.

## Request (verbatim)

"Also onto the backlog: would be nice with a calendar view of tasks, and the ability to also put times
like 13:00, or 1:15pm or 1pm to add a time to a dated tasks as well (default to "today" if no date
provided. A later step would be full calendar integration with Google and Microsoft calendars for two
way sync, possibility to add multiple calendars. But calendar view can come before any calendar sync."
(product owner, 2026-11-27)

## What exists

- Times in quick capture: "13:00", "1:15pm", "1pm", "3 pm", "noon", optionally after "at"; a time
  next to a date is that date's time; a time with no date is today, or tomorrow once that time has
  passed (R-3.7.5).
- `@due` and `@start` take a time (`YYYY-MM-DDTHH:MM`, R-3.1.x); the agenda lists tasks due in a date
  range (R-3.2.26).
- Editing a task's date and time without opening its note comes with
  docs/proposals/projects-tasks-notes-ux.md (editable detail panel).
- A read-only ICS feed is already on the "Later" list (SPEC §7).

## Summary (first sketch)

1. **Calendar view** (before any sync): day, week and month views of dated tasks; timed tasks at
   their time, dated ones in an all-day row; drag to reschedule (date and time) and to set a time;
   click an empty slot to add a task at that time; the same To do · Done · All toggle.
2. **Calendar sync** (later): connect Google and Microsoft calendars, several per account and several
   accounts; two-way: calendar events shown beside tasks, tasks with a time optionally written to a
   chosen calendar, and changes on either side kept in step. Accounts and tokens live on the server
   (never in vault files); runs through `allmend-server`.

## Q. Questions for the user (to settle when it is picked up)

1. A time with no date once that time has passed today: today (overdue at once) or tomorrow (as now)?
   (Asked 2026-11-27; see Q-a.)
2. Calendar view: which views first (week, month, day)? Week start follows the locale (as now).
3. Do tasks have a duration (`@est` exists) shown as a block length, or a fixed default block?
4. Sync: which tasks go to a calendar (all timed tasks, per project, per tag, chosen ones)? Do events
   from calendars become tasks, or only show beside them?
5. Sync conflicts: the same merge rules as sync (later edit wins per field), or ask?

## Q-a. Answers

"already passed time: go for tomorrow. Remember our rules: we present, and accept entries in system
timezone, but always store in UTC, so changes can follow any timezone changes just like Google Calendar et
al." (product owner, 2026-11-27): §Q1 stays as built (R-3.7.5: a time with no date that has passed today is
tomorrow). The time-zone rule is taken up as its own change (see the work file / the decision it leads to).

## Built
