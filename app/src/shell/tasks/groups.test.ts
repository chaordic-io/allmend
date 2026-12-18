// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { PlainDate, VaultId } from "../../core/types";
import { task } from "../../test/fakeCore";
import { present } from "../../test/render";
import { addDays } from "./dates";
import { EMPTY_DAYS_AHEAD, EMPTY_DAYS_STEP, emptyDays, groupHeading, groupKey, headingDate, headingsFor, sameGroup, type GroupHeading } from "./groups";

const today = "2026-11-25" as PlainDate;

describe("R-3.6.30: group headings", () => {
  it("head due groups as overdue, today, tomorrow, a day or no date", () => {
    const due = (d: PlainDate | null) => groupHeading(task("x", { group: "due", due: d }), today);
    expect(due(addDays(today, -9))).toEqual({ kind: "overdue" });
    expect(due(addDays(today, -1))).toEqual({ kind: "overdue" });
    expect(due(today)).toEqual({ kind: "today" });
    expect(due(addDays(today, 1))).toEqual({ kind: "tomorrow" });
    expect(due(addDays(today, 40))).toEqual({ kind: "day", date: "2027-01-04" });
    expect(due(null)).toEqual({ kind: "noDate" });
  });

  it("head project groups by the project, and rows of an ungrouped list not at all", () => {
    const web = { key: "web", title: "Website" };
    expect(groupHeading(task("x", { group: "project", project: web }), today)).toEqual({ kind: "project", key: "web", title: "Website" });
    expect(groupHeading(task("x", { group: "project" }), today)).toEqual({ kind: "noProject" });
    expect(groupHeading(task("x", { due: today }), today)).toBeNull();
  });

  it("head a list shown with Done by completion day, a cancelled task by its cancel date (R-3.6.45)", () => {
    const done = groupHeading(task("x", { group: "done", status: "done", done: today }), today);
    expect(done).toEqual({ kind: "completed", date: today });
    expect(groupHeading(task("x", { group: "done", status: "cancelled", cancelled: addDays(today, -2) }), today)).toEqual({ kind: "completed", date: addDays(today, -2) });
    const rows = [0, 0, -1].map((n, i) => task(`d${String(i)}`, { line: i + 1, group: "done", status: "done", done: addDays(today, n) }));
    expect(headingsFor(rows, today).map((h) => h?.kind ?? null)).toEqual(["completed", null, "completed"]);
  });

  it("put one heading above all overdue days, then one per day", () => {
    const rows = [-3, -1, 0, 0, 2].map((n, i) => task(`t${String(i)}`, { line: i + 1, group: "due", due: addDays(today, n) }));
    expect(headingsFor(rows, today).map((h) => h?.kind ?? null)).toEqual(["overdue", null, "today", null, "day"]);
  });

  it("head the overdue tasks of every vault once, as the core merges them", () => {
    // vault_core::session::merge orders the vaults' rows together, so a task from another vault
    // joins the same run (and heading) instead of starting a second one.
    const team = "v-team" as VaultId;
    const rows = [
      task("Team, 3 days late", { vault: team, group: "due", due: addDays(today, -3) }),
      task("Mine, yesterday", { group: "due", due: addDays(today, -1) }),
      task("Mine, next week", { group: "due", due: addDays(today, 7) }),
    ];
    expect(headingsFor(rows, today).map((h) => h?.kind ?? null)).toEqual(["overdue", null, "day"]);
  });

  it("start a heading exactly where the group changes", () => {
    fc.assert(
      fc.property(fc.array(fc.integer({ min: -5, max: 5 }), { maxLength: 30 }), (offsets) => {
        const rows = [...offsets].sort((a, b) => a - b).map((n, i) => task(`t${String(i)}`, { line: i + 1, group: "due", due: addDays(today, n) }));
        const headings = headingsFor(rows, today);
        rows.forEach((row, i) => {
          const mine = groupHeading(row, today);
          const before = i === 0 ? null : groupHeading(present(rows[i - 1]), today);
          const starts = mine !== null && (before === null || !sameGroup(before, mine));
          expect(headings[i] !== null).toBe(starts);
        });
      }),
    );
  });
});

describe("R-3.6.57: a list grouped by status (R-3.2.25)", () => {
  const row = (extra: Parameters<typeof task>[1]) => task("x", { group: "status", ...extra });

  // "No status", not "To do": docs/decisions/2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md.
  it("R-3.6.57: heads No status, each status as the core shows it, Done and Cancelled", () => {
    expect(groupHeading(row({}), today)).toEqual({ kind: "noStatus" });
    expect(groupHeading(row({ status_name: "Blocked" }), today)).toEqual({ kind: "status", name: "Blocked" });
    expect(groupHeading(row({ status: "done", done: today }), today)).toEqual({ kind: "done" });
    expect(groupHeading(row({ status: "cancelled", cancelled: today }), today)).toEqual({ kind: "cancelled" });
  });

  it("R-3.6.57: starts a group where the status changes, in the core's order, one name in any case", () => {
    const rows = [row({}), row({}), row({ status_name: "In progress" }), row({ status_name: "in progress" }), row({ status_name: "Blocked" }), row({ status: "done" }), row({ status: "cancelled" })];
    expect(headingsFor(rows, today)).toEqual([
      { kind: "noStatus" },
      null,
      { kind: "status", name: "In progress" },
      null,
      { kind: "status", name: "Blocked" },
      { kind: "done" },
      { kind: "cancelled" },
    ]);
    expect(sameGroup({ kind: "status", name: "Waiting" }, { kind: "status", name: "Blocked" })).toBe(false);
  });
});

describe("R-3.6.67: a row's group by name, so a subtask nests only under a parent in its group", () => {
  it("names two headings alike exactly when they are the same group", () => {
    const heading: fc.Arbitrary<GroupHeading> = fc.oneof(
      fc.constantFrom<GroupHeading>({ kind: "overdue" }, { kind: "today" }, { kind: "tomorrow" }, { kind: "noDate" }, { kind: "noProject" }, { kind: "noStatus" }, { kind: "done" }, { kind: "cancelled" }),
      fc.constantFrom("2026-11-27", "2026-11-28").map((date): GroupHeading => ({ kind: "day", date: date as PlainDate })),
      fc.constantFrom("2026-11-27", null).map((date): GroupHeading => ({ kind: "completed", date: date as PlainDate | null })),
      fc.constantFrom("web", "garden").map((key): GroupHeading => ({ kind: "project", key, title: key })),
      fc.constantFrom("Blocked", "blocked", "Waiting").map((name): GroupHeading => ({ kind: "status", name })),
    );
    fc.assert(
      fc.property(heading, heading, (a, b) => {
        expect(groupKey(a) === groupKey(b)).toBe(sameGroup(a, b));
      }),
    );
    expect(groupKey(null)).toBe("");
  });
});

// Product owner, 2026-12-18: Upcoming shows days without tasks too, so the gaps show and tasks can
// be added to or dropped on them; past the last task, a week more each time the end comes into view.
describe("R-3.6.30: Upcoming's days without tasks", () => {
  const rows = (dues: readonly (PlainDate | null)[]) => dues.map((due) => task("x", { group: "due", due }));
  /** Every day the list heads, in order: those with tasks and the empty ones. */
  const headed = (dues: readonly (PlainDate | null)[], extra: number) => {
    const headings = headingsFor(rows(dues), today);
    const fill = emptyDays(headings, today, extra);
    const out: PlainDate[] = [];
    headings.forEach((heading, i) => {
      if (i === fill.endAt) out.push(...fill.end);
      out.push(...(fill.before.get(i) ?? []));
      const date = heading === null ? null : headingDate(heading, today);
      if (date !== null) out.push(date);
    });
    if (fill.endAt === headings.length) out.push(...fill.end);
    return { out, fill };
  };

  it("heads today, the gaps and a week past the last task; overdue and undated tasks add no days", () => {
    const { out, fill } = headed([addDays(today, -3), addDays(today, 2), addDays(today, 2), addDays(today, 4)], EMPTY_DAYS_STEP);
    expect(out).toEqual(Array.from({ length: 5 + EMPTY_DAYS_STEP }, (_, i) => addDays(today, i)));
    expect(fill.more).toBe(true);
    // Under a "No due date" group the end days go above it, and no more come (they would push it away).
    const undated = headed([addDays(today, 1), null], EMPTY_DAYS_STEP);
    expect(undated.fill.endAt).toBe(1);
    expect(undated.out).toEqual(Array.from({ length: 2 + EMPTY_DAYS_STEP }, (_, i) => addDays(today, i)));
    expect(undated.fill.more).toBe(false);
    // An empty list of due rows still heads today and the week after it.
    expect(headed([], EMPTY_DAYS_STEP).out).toEqual(Array.from({ length: EMPTY_DAYS_STEP }, (_, i) => addDays(today, i)));
  });

  it("stops a year ahead: a task further on is headed without the days before it, and no more come", () => {
    const far = addDays(today, 1000);
    const { out, fill } = headed([far], EMPTY_DAYS_STEP);
    expect(out).toHaveLength(EMPTY_DAYS_AHEAD + 1);
    expect(out.at(-2)).toBe(addDays(today, EMPTY_DAYS_AHEAD - 1));
    expect(out.at(-1)).toBe(far);
    expect(fill.more).toBe(false);
    // Scrolling on never passes the year either.
    expect(headed([], 10_000).out).toHaveLength(EMPTY_DAYS_AHEAD);
    expect(headed([], 10_000).fill.more).toBe(false);
  });

  it("heads every day once, in order, from today to past the last task, over any rows", () => {
    const due = fc.option(fc.integer({ min: -10, max: 60 }).map((n) => addDays(today, n)), { nil: null });
    fc.assert(
      fc.property(fc.array(due, { maxLength: 20 }), fc.integer({ min: 1, max: 30 }), (dues, extra) => {
        // As the core sorts them: dated first, by date; undated last.
        const sorted = [...dues].sort((a, b) => (a === null ? 1 : b === null ? -1 : a.localeCompare(b)));
        const { out } = headed(sorted, extra);
        const last = sorted.filter((d): d is PlainDate => d !== null && d >= today).reduce<PlainDate>((m, d) => (d > m ? d : m), addDays(today, -1));
        expect(out).toEqual(Array.from({ length: Math.round((Date.parse(last) - Date.parse(today)) / 86_400_000) + 1 + extra }, (_, i) => addDays(today, i)));
      }),
    );
  });

  it("heads a day at most once when rows come out of order (a move shown before the list is sorted again)", () => {
    fc.assert(
      fc.property(fc.array(fc.integer({ min: 0, max: 20 }).map((n) => addDays(today, n)), { maxLength: 12 }), (dues) => {
        const { out } = headed(dues, EMPTY_DAYS_STEP);
        const filled = out.filter((d, i) => out.indexOf(d) !== i);
        // Only days that rows head themselves may repeat (out of order); an empty day never does.
        for (const d of filled) expect(dues).toContain(d);
      }),
    );
  });
});
