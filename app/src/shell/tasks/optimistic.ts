// SPDX-License-Identifier: AGPL-3.0-or-later
// Writes a list shows at once (R-3.6.154; step 12k, the owner's question 5 taken as recommended:
// assumed 2026-12-04, not confirmed; decision 2026-12-04-step-12k-owner-questions-taken-as-recommended):
// a tick, a priority, an in-between status or a due date shows on the row with the next frame,
// while the write goes to the core. A write that fails is taken back from the row, and the
// failure is said as every failed write is (the error toast); the file was never changed, so
// nothing is lost. A reload that lands while the write is still out never undoes what the row
// shows; after the write, the row's change goes once a reload shows it (or the row left the list,
// or two reloads came without it: then the reload is the truth).
// To go back to showing a change after the write: make `patchOf` answer null for every op.
import { createContext, useCallback, useMemo, useState } from "react";
import type { DateValueText, Op, TaskRow } from "../../core/types";
import { rowKey } from "./tree";

/** What a list does around a write (./useTaskActions.ts): `begin` before it, the answer after. */
export interface Optimism {
  /**
   * The write of `ops` on `row` starts: shown on the row now; call the answer with whether it
   * went through. Null for a write the row can't show (it shows once done).
   */
  readonly begin: (row: TaskRow, ops: readonly Op[]) => ((ok: boolean) => void) | null;
}

/** The longest a write waits for its frame: a hidden page draws no frames, and the write must still go. */
export const PAINT_WAIT_MS = 100;

/**
 * Resolves after the next frame has been painted (a frame, then a task after it), or after
 * PAINT_WAIT_MS where no frame comes (a hidden page, a test DOM without frames).
 */
export function afterPaint(): Promise<void> {
  return new Promise((resolve) => {
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      resolve();
    };
    const fallback = setTimeout(finish, PAINT_WAIT_MS);
    // Two frames: WebKit can run a task queued from a frame's callback before that frame is on
    // screen, so the change shows only once the next frame has begun (the first frame of a tick
    // measured 85–90 ms there with one).
    if (typeof requestAnimationFrame === "function")
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          setTimeout(() => {
            clearTimeout(fallback);
            finish();
          }, 0);
        });
      });
  });
}

/** The list a task view shows its rows in, for the writes made from inside it (the detail panel, menus). */
export const OptimismContext = createContext<Optimism | null>(null);

type Patch = Partial<Pick<TaskRow, "status" | "status_name" | "priority" | "due" | "due_time" | "due_value">>;

/** What `op` changes on `row` as it shows, or null for an op shown only after the write. */
function patchOfOp(row: TaskRow, op: Op): Patch | null {
  // Ticking clears the in-between status (R-3.1.65). A recurring task's tick inserts its next
  // instance directly above its line (R-3.1.47), the open instance taking the line the tick was
  // shown on: shown once the core has written it.
  if (op.kind === "complete") return row.recurring ? null : { status: "done", status_name: null };
  if (op.kind === "reopen") return { status: "open" };
  // Cancelling removes `@status` (R-3.1.65).
  if (op.kind === "cancel") return { status: "cancelled", status_name: null };
  // A status picked on a done or cancelled task reopens it (R-3.1.66).
  if (op.kind === "set_status") return row.status !== "open" ? { status: "open", status_name: op.status } : { status_name: op.status };
  if (op.kind === "set_priority") return { priority: op.priority };
  if (op.kind === "set_due") {
    // Cleared: the due token goes.
    if (op.due === null) return { due: null, due_time: null, due_value: null };
    // A plain date is the due token's text as written (`@due(2026-12-10)`, R-3.1.62).
    if (row.due_time === null) return { due: op.due, due_time: null, due_value: op.due as unknown as DateValueText };
    // A time is kept at its local time of day (R-3.1.62, R-3.6.14): only the day shows at once;
    // the token as written is the core's to say.
    return { due: op.due };
  }
  // Every other op shows once the write is done.
  return null;
}

/** What `ops` change on `row` together, or null when any of them is shown only after the write. */
export function patchOf(row: TaskRow, ops: readonly Op[]): Patch | null {
  let patch: Patch = {};
  for (const op of ops) {
    const one = patchOfOp(row, op);
    if (one === null) return null;
    patch = { ...patch, ...one };
  }
  return ops.length === 0 ? null : patch;
}

/**
 * The row a write is kept for: its `@id` where it has one, so a line that moves (a next instance
 * inserted above, an outside edit, a sync) keeps the change on its task; else its line.
 */
function keyOf(row: TaskRow): string {
  return row.id === null ? rowKey(row) : `${row.vault}\u0000@${row.id}`;
}

interface Pending {
  readonly id: number;
  readonly key: string;
  readonly patch: Patch;
  /** The write answered (and went through). */
  readonly settled: boolean;
  /** Reloads since it settled that did not show the change. */
  readonly reloads: number;
}

/** Whether `rows` show `p`: its row there with the patched fields, or its row gone. */
function shown(p: Pending, rows: readonly TaskRow[]): boolean {
  const row = rows.find((r) => keyOf(r) === p.key);
  if (row === undefined) return true;
  return (Object.keys(p.patch) as (keyof Patch)[]).every((k) => row[k] === p.patch[k]);
}

/** Reloads after a write without its change, after which the reload is believed. */
const RELOADS_TO_BELIEVE = 2;

let nextId = 0;

/**
 * The rows with the changes of the writes in flight over them, and the list's `Optimism` to
 * hand to its writes. The rows keep their objects while nothing pending changes.
 */
export function useOptimisticRows(rowsIn: readonly TaskRow[]): { readonly rows: readonly TaskRow[]; readonly optimism: Optimism } {
  const [pending, setPending] = useState<readonly Pending[]>([]);
  // A new answer from the core (a reload): what it shows of the settled writes is dropped.
  const [seen, setSeen] = useState(rowsIn);
  let current = pending;
  if (seen !== rowsIn) {
    current = pending.flatMap((p) => {
      if (!p.settled) return [p];
      if (shown(p, rowsIn) || p.reloads + 1 >= RELOADS_TO_BELIEVE) return [];
      return [{ ...p, reloads: p.reloads + 1 }];
    });
    setSeen(rowsIn);
    if (current.length !== pending.length || current.some((p, i) => p !== pending[i])) setPending(current);
  }
  const begin = useCallback((row: TaskRow, ops: readonly Op[]) => {
    const patch = patchOf(row, ops);
    if (patch === null) return null;
    nextId += 1;
    const id = nextId;
    const key = keyOf(row);
    setPending((list) => [...list.filter((p) => p.key !== key), { id, key, patch, settled: false, reloads: 0 }]);
    return (ok: boolean) => {
      // Failed: taken back (the failure is said by the write itself). Through: kept until a reload shows it.
      setPending((list) => (ok ? list.map((p) => (p.id === id ? { ...p, settled: true } : p)) : list.filter((p) => p.id !== id)));
    };
  }, []);
  const optimism = useMemo<Optimism>(() => ({ begin }), [begin]);
  const rows = useMemo(() => {
    if (current.length === 0) return rowsIn;
    const byKey = new Map(current.map((p) => [p.key, p.patch]));
    return rowsIn.map((row) => {
      const patch = byKey.get(keyOf(row));
      return patch === undefined ? row : { ...row, ...patch };
    });
  }, [rowsIn, current]);
  return { rows, optimism };
}
