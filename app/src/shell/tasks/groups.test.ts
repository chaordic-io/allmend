// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { PlainDate, VaultId } from "../../core/types";
import { task } from "../../test/fakeCore";
import { present } from "../../test/render";
import { addDays } from "./dates";
import { groupHeading, groupKey, headingsFor, sameGroup, type GroupHeading } from "./groups";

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
