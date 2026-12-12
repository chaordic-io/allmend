// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { NotePath, TaskRow } from "../../core/types";
import { task } from "../../test/fakeCore";
import { rowKey, subtaskFieldAfter, subtreeKeys, taskTree } from "./tree";

/** The value, which the test knows is there. */
function present<T>(value: T | undefined): T {
  if (value === undefined) throw new Error("missing");
  return value;
}

/** A note's tasks at the given depths (each at most one deeper than the one before), in file order. */
function note(depths: readonly number[], path = "n.md"): TaskRow[] {
  const rows: TaskRow[] = [];
  const stack: TaskRow[] = [];
  depths.forEach((wanted, i) => {
    const depth = Math.min(wanted, stack.length);
    stack.length = depth;
    const parent = stack.at(-1) ?? null;
    const row = task(`T${String(i)}`, {
      path: path as NotePath,
      line: i + 2,
      depth,
      parent: parent === null ? null : { line: parent.line, id: parent.id, title: parent.title, status: parent.status },
    });
    rows.push(row);
    stack.push(row);
  });
  return rows;
}

describe("R-3.6.67: subtasks nest under their parents in a list", () => {
  it("nests a subtask under its parent, and names the parent of one shown alone", () => {
    const [a, b, c, d] = note([0, 1, 2, 0]);
    if (a === undefined || b === undefined || c === undefined || d === undefined) throw new Error("rows");
    // The middle subtask is not in the list (done, filtered): its subtask shows alone.
    const tree = taskTree([a, c, d]);
    expect(tree.map((t) => [t.row.title, t.level, t.breadcrumb])).toEqual([
      ["T0", 1, null],
      ["T2", 1, "T1"],
      ["T3", 1, null],
    ]);
    const full = taskTree([a, b, c, d]);
    expect(full.map((t) => [t.row.title, t.level, t.posinset, t.setsize, t.children, t.expanded])).toEqual([
      ["T0", 1, 1, 2, 1, true],
      ["T1", 2, 1, 1, 1, true],
      ["T2", 3, 1, 1, 0, false],
      ["T3", 1, 2, 2, 0, false],
    ]);
  });

  it("puts a subtask under its parent wherever the core sorted it, unless the two are in different groups", () => {
    const [a, b] = note([0, 1]);
    if (a === undefined || b === undefined) throw new Error("rows");
    // Sorted with the subtask first (say by due date): it still shows under its parent.
    expect(taskTree([b, a]).map((t) => [t.row.title, t.level])).toEqual([
      ["T0", 1],
      ["T1", 2],
    ]);
    // In another group (another day in Upcoming): on its own, with its parent named.
    const grouped = taskTree([a, b], { groupOf: (row) => (row === a ? "today" : "tomorrow") });
    expect(grouped.map((t) => [t.row.title, t.level, t.breadcrumb])).toEqual([
      ["T0", 1, null],
      ["T1", 1, "T0"],
    ]);
  });

  it("folds a parent's subtasks away, and lists all in the core's order when not nesting", () => {
    const rows = note([0, 1, 1, 0]);
    const folded = taskTree(rows, { collapsed: (row) => row.title === "T0" });
    expect(folded.map((t) => t.row.title)).toEqual(["T0", "T3"]);
    expect(folded[0]).toMatchObject({ children: 2, expanded: false });
    const flat = taskTree(rows, { nest: false });
    expect(flat.map((t) => [t.row.title, t.level, t.breadcrumb])).toEqual([
      ["T0", 1, null],
      ["T1", 1, "T0"],
      ["T2", 1, "T0"],
      ["T3", 1, null],
    ]);
  });

  it("names a shown row's subtree, for drops (a parent never moves into its own subtree)", () => {
    const rows = note([0, 1, 2, 0]);
    const tree = taskTree(rows);
    const top = rows[0];
    if (top === undefined) throw new Error("rows");
    expect([...subtreeKeys(tree, rowKey(top))]).toEqual(rows.slice(0, 3).map(rowKey));
    expect(subtreeKeys(tree, "nowhere").size).toBe(0);
  });

  it("puts \"Add subtask\"'s field after the last shown row of the row's subtree (R-3.6.158)", () => {
    const rows = note([0, 1, 2, 1, 0]);
    const tree = taskTree(rows);
    const at = (i: number) => subtaskFieldAfter(tree, rowKey(present(rows[i])));
    expect([at(0), at(1), at(2), at(3), at(4)]).toEqual([3, 2, 2, 3, 4]);
    expect(subtaskFieldAfter(tree, "nowhere")).toBe(-1);
    // Any nesting and folds: the row after the field (if any) is outside the subtree, at the
    // row's level or above; every row between the row and the field is in it.
    fc.assert(
      fc.property(fc.array(fc.nat(4), { minLength: 1, maxLength: 30 }), fc.array(fc.boolean(), { minLength: 30, maxLength: 30 }), fc.nat(29), (depths, folds, pick) => {
        const all = note(depths);
        const folded = new Set(all.filter((_, i) => folds[i] === true).map(rowKey));
        const shown = taskTree(all, { collapsed: (row) => folded.has(rowKey(row)) });
        const start = pick % shown.length;
        const top = present(shown[start]);
        const end = subtaskFieldAfter(shown, top.key);
        expect(end).toBeGreaterThanOrEqual(start);
        for (let i = start + 1; i <= end; i += 1) expect(present(shown[i]).level).toBeGreaterThan(top.level);
        const after = shown[end + 1];
        if (after !== undefined) expect(after.level).toBeLessThanOrEqual(top.level);
      }),
    );
  });

  it("never shows a row twice, keeps every row it does not fold, and shows each subtask under its parent or with a breadcrumb", () => {
    // Any nesting, any subset of the note's tasks (a filter), in any order (a sort), any folds.
    const arb = fc.record({
      depths: fc.array(fc.nat(5), { minLength: 1, maxLength: 40 }),
      keep: fc.array(fc.boolean(), { minLength: 40, maxLength: 40 }),
      order: fc.array(fc.nat(), { minLength: 40, maxLength: 40 }),
      folds: fc.array(fc.boolean(), { minLength: 40, maxLength: 40 }),
      groups: fc.array(fc.nat(2), { minLength: 40, maxLength: 40 }),
    });
    fc.assert(
      fc.property(arb, ({ depths, keep, order, folds, groups }) => {
        const all = note(depths);
        const listed = all
          .map((row, i) => ({ row, i }))
          .filter(({ i }) => keep[i] === true)
          .sort((x, y) => (order[x.i] ?? 0) - (order[y.i] ?? 0))
          .map(({ row }) => row);
        const folded = new Set(all.filter((_, i) => folds[i] === true).map(rowKey));
        const groupOf = (row: TaskRow) => String(groups[row.line] ?? 0);
        const tree = taskTree(listed, { groupOf, collapsed: (row) => folded.has(rowKey(row)) });
        const keys = tree.map((t) => t.key);
        expect(new Set(keys).size).toBe(keys.length);
        const shownAt = new Map(tree.map((t, i) => [t.key, i]));
        tree.forEach((t, i) => {
          if (t.parentKey !== null) {
            // Under its shown parent: the parent is shown earlier, one level up, open, in its group.
            const p = shownAt.get(t.parentKey);
            expect(p).toBeDefined();
            const parent = tree[p ?? -1];
            expect(parent?.level).toBe(t.level - 1);
            expect(parent?.expanded).toBe(true);
            expect(p).toBeLessThan(i);
            expect(t.parentKey).toBe(`${t.row.vault}:${t.row.path}:${String(t.row.parent?.line)}`);
          } else if (t.row.parent !== null) {
            expect(t.breadcrumb).toBe(t.row.parent.title);
          } else {
            expect(t.breadcrumb).toBeNull();
          }
        });
        // Every listed row is shown, unless a folded parent above it hides it.
        const hidden = listed.filter((row) => !shownAt.has(rowKey(row)));
        const foldedShown = tree.filter((t) => t.children > 0 && !t.expanded).length;
        if (foldedShown === 0) expect(hidden).toEqual([]);
        // An open parent shows each of its subtasks in the list under it; a folded one none.
        tree.forEach((t) => {
          const under = tree.filter((s) => s.parentKey === t.key);
          expect(under).toHaveLength(t.expanded ? t.children : 0);
        });
      }),
      { numRuns: 300 },
    );
  });

  it("lays out thousands of deeply nested rows in one pass", () => {
    // 20 chains of 500 nested tasks, 10,000 rows: quadratic work would take seconds.
    const rows = Array.from({ length: 20 }, (_, n) => note(Array.from({ length: 500 }, (_, d) => d), `c${String(n)}.md`)).flat();
    const start = performance.now();
    const tree = taskTree(rows);
    const took = performance.now() - start;
    expect(tree).toHaveLength(10_000);
    expect(Math.max(...tree.map((t) => t.level))).toBe(500);
    // Not a budget: a complexity guard, 500 ms against the seconds quadratic work would take.
    expect(took).toBeLessThan(500);
  });
});
