// SPDX-License-Identifier: AGPL-3.0-or-later
// Nested subtasks in a task list (R-3.6.67): the core lists the tasks that match, each naming its
// parent (R-3.2.32); the list shows a subtask under its parent's row when the parent is in the
// list too and in the same group, else on its own with a breadcrumb ("in: <parent>"). A parent's
// subtasks fold away under its chevron. One pass over the rows, whatever the nesting: a list of
// thousands of deeply nested tasks costs no quadratic work.
import type { TaskRow } from "../../core/types";

/** A row of the list as shown: where it sits in the tree. */
export interface TreeRow {
  readonly row: TaskRow;
  /** Its index in the core's rows. */
  readonly index: number;
  /** Its key in the list (vault, note and line). */
  readonly key: string;
  /** 1 at the top of the list, 2 under a shown parent, and so on (`aria-level`). */
  readonly level: number;
  /** Its position among its siblings, 1-based, and their number (`aria-posinset`, `aria-setsize`). */
  readonly posinset: number;
  readonly setsize: number;
  /** The key of the row it is shown under, or null at the top of the list. */
  readonly parentKey: string | null;
  /** How many of its subtasks are in the list (shown or folded). */
  readonly children: number;
  /** For a row with subtasks in the list: whether they are shown. */
  readonly expanded: boolean;
  /** A subtask shown without its parent: the parent's title (R-3.6.67); else null. */
  readonly breadcrumb: string | null;
}

/** A row's key in a list: unique per vault, note and line. */
export const rowKey = (row: TaskRow): string => `${row.vault}:${row.path}:${String(row.line)}`;

const parentKeyOf = (row: TaskRow): string | null => (row.parent === null ? null : `${row.vault}:${row.path}:${String(row.parent.line)}`);

/**
 * The rows as the list shows them, in order. `nest` false lists every row where the core put it
 * (a ranked list: search), each subtask with its breadcrumb. `groupOf` names a row's group: a
 * subtask nests only under a parent in the same group. `collapsed` says whether a parent's
 * subtasks are folded away; folded rows are left out.
 */
export function taskTree(
  rows: readonly TaskRow[],
  { nest = true, groupOf = () => "", collapsed = () => false }: { readonly nest?: boolean; readonly groupOf?: (row: TaskRow) => string; readonly collapsed?: (row: TaskRow) => boolean } = {},
): readonly TreeRow[] {
  const keys = rows.map(rowKey);
  const at = new Map<string, number>();
  keys.forEach((key, i) => {
    if (!at.has(key)) at.set(key, i);
  });
  const groups = nest ? rows.map(groupOf) : [];
  // A subtask's parent comes before it in its note (R-3.1.19), so following parents always
  // ends: no row can be its own ancestor, whatever order the core sorted them in.
  const parentOf = rows.map((row, i) => {
    if (!nest || row.parent === null || row.parent.line >= row.line) return -1;
    const key = parentKeyOf(row);
    const p = key === null ? undefined : at.get(key);
    return p === undefined || p === i || groups[p] !== groups[i] ? -1 : p;
  });
  const children: number[][] = rows.map(() => []);
  const roots: number[] = [];
  parentOf.forEach((p, i) => {
    if (p < 0) roots.push(i);
    else children[p]?.push(i);
  });
  const out: TreeRow[] = [];
  // Depth first, without recursion: nesting can be as deep as the notes make it.
  const stack: { i: number; level: number; pos: number; size: number; parent: string | null }[] = [];
  const push = (list: readonly number[], level: number, parent: string | null) => {
    for (let k = list.length - 1; k >= 0; k -= 1) stack.push({ i: list[k] ?? 0, level, pos: k + 1, size: list.length, parent });
  };
  push(roots, 1, null);
  for (let next = stack.pop(); next !== undefined; next = stack.pop()) {
    const row = rows[next.i];
    if (row === undefined) continue;
    const kids = children[next.i] ?? [];
    const expanded = kids.length > 0 && !collapsed(row);
    const key = keys[next.i] ?? rowKey(row);
    out.push({
      row,
      index: next.i,
      key,
      level: next.level,
      posinset: next.pos,
      setsize: next.size,
      parentKey: next.parent,
      children: kids.length,
      expanded,
      breadcrumb: next.parent === null && row.parent !== null ? row.parent.title : null,
    });
    if (expanded) push(kids, next.level + 1, key);
  }
  return out;
}

/** The keys of the row `key` and every row shown under it: shown in order, a subtree is the run of deeper rows after it. */
export function subtreeKeys(tree: readonly TreeRow[], key: string): ReadonlySet<string> {
  const start = tree.findIndex((t) => t.key === key);
  const out = new Set<string>();
  const top = tree[start];
  if (top === undefined) return out;
  out.add(top.key);
  for (let i = start + 1; i < tree.length; i += 1) {
    const t = tree[i];
    if (t === undefined || t.level <= top.level) break;
    out.add(t.key);
  }
  return out;
}

/**
 * Where "Add subtask"'s field goes under the row `key` (R-3.6.158): after the last row of its
 * subtree as shown, so a new subtask, which goes last, shows right above the field. -1 when the
 * row is not in the list.
 */
export function subtaskFieldAfter(tree: readonly TreeRow[], key: string): number {
  const start = tree.findIndex((t) => t.key === key);
  if (start < 0) return -1;
  return start + subtreeKeys(tree, key).size - 1;
}
