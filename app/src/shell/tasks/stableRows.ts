// SPDX-License-Identifier: AGPL-3.0-or-later
// The rows a list shows keep their objects across a reload when they are unchanged (R-3.6.154):
// after a write the core answers with every row anew, and the memoised rows (./TaskListRow.tsx)
// would all render again for the one that changed. A row equal to the one shown before (same
// key, same fields) is the object shown before, and a tree row likewise.
import { useState } from "react";
import type { TaskRow } from "../../core/types";
import { rowKey, type TreeRow } from "./tree";

/** Each row's fields as text, once per row object: rows are compared by them. */
const textOf = new WeakMap<TaskRow, string>();
function fieldsOf(row: TaskRow): string {
  let text = textOf.get(row);
  if (text === undefined) {
    text = JSON.stringify(row);
    textOf.set(row, text);
  }
  return text;
}

/**
 * `next`, with each item equal to the one of `previous` under the same key (`keyOf`, `equal`)
 * replaced by that object; `previous` itself when nothing changed at all (no item, no order).
 */
export function keepSame<T>(previous: readonly T[] | null, next: readonly T[], keyOf: (item: T) => string, equal: (a: T, b: T) => boolean): readonly T[] {
  if (previous === null || previous === next) return next;
  const byKey = new Map(previous.map((item) => [keyOf(item), item]));
  let changed = previous.length !== next.length;
  const out = next.map((item, i) => {
    const old = byKey.get(keyOf(item));
    if (old !== undefined && equal(old, item)) {
      if (previous[i] !== old) changed = true;
      return old;
    }
    changed = true;
    return item;
  });
  return changed ? out : previous;
}

/**
 * `next`, with each row equal to one of `previous` (by key and fields) replaced by that object;
 * `previous` itself when nothing changed at all.
 */
export function keepSameRows(previous: readonly TaskRow[] | null, next: readonly TaskRow[]): readonly TaskRow[] {
  return keepSame(previous, next, rowKey, (a, b) => fieldsOf(a) === fieldsOf(b));
}

const sameTreeRow = (a: TreeRow, b: TreeRow): boolean =>
  a.row === b.row &&
  a.index === b.index &&
  a.key === b.key &&
  a.level === b.level &&
  a.posinset === b.posinset &&
  a.setsize === b.setsize &&
  a.parentKey === b.parentKey &&
  a.children === b.children &&
  a.expanded === b.expanded &&
  a.breadcrumb === b.breadcrumb;

/** `next`, with each tree row equal to the one of `previous` with its key replaced by that object. */
export function keepSameTree(previous: readonly TreeRow[] | null, next: readonly TreeRow[]): readonly TreeRow[] {
  return keepSame(previous, next, (t) => t.key, sameTreeRow);
}

/**
 * `input` merged with what was shown for the input before (`merge(shown, input)`), kept from
 * render to render as React keeps derived state: set during render, React renders again at once
 * with it. The same `input` again gives what was shown for it.
 */
export function useKept<T>(input: T, merge: (shown: T, input: T) => T): T {
  const [kept, setKept] = useState<{ readonly input: T; readonly shown: T }>(() => ({ input, shown: input }));
  if (kept.input === input) return kept.shown;
  const shown = merge(kept.shown, input);
  setKept({ input, shown });
  return shown;
}
