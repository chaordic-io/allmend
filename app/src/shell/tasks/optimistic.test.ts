// SPDX-License-Identifier: AGPL-3.0-or-later
// A write a list shows at once (./optimistic.ts; R-3.6.154, assumed 2026-12-04, not confirmed):
// shown before the core answers, taken back when it fails, never undone by a reload that raced it.
import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { DateValueText, Op, PlainDate, TaskRow } from "../../core/types";
import { task } from "../../test/fakeCore";
import { afterPaint, PAINT_WAIT_MS, patchOf, useOptimisticRows } from "./optimistic";
import { refOf } from "./useTaskActions";

const a = task("A");
const b = task("B", { line: 4 });
const complete = (row: TaskRow): Op => ({ kind: "complete", task: refOf(row) });

function list(initial: readonly TaskRow[]) {
  return renderHook(({ rows }) => useOptimisticRows(rows), { initialProps: { rows: initial } });
}

describe("R-3.6.154: patchOf", () => {
  it("shows a tick, a reopen, a cancel, a status, a priority and a due date; nothing else", () => {
    expect(patchOf(a, [complete(a)])).toEqual({ status: "done", status_name: null });
    expect(patchOf(a, [{ kind: "reopen", task: refOf(a) }])).toEqual({ status: "open" });
    // Cancelling removes `@status` (R-3.1.65).
    expect(patchOf(a, [{ kind: "cancel", task: refOf(a) }])).toEqual({ status: "cancelled", status_name: null });
    expect(patchOf(a, [{ kind: "set_status", task: refOf(a), status: "Waiting" }])).toEqual({ status_name: "Waiting" });
    expect(patchOf(a, [{ kind: "set_priority", task: refOf(a), priority: "high" }])).toEqual({ priority: "high" });
    expect(patchOf(a, [{ kind: "set_due", task: refOf(a), due: "2026-12-10" as PlainDate }])).toEqual({ due: "2026-12-10", due_time: null, due_value: "2026-12-10" });
    expect(patchOf(a, [{ kind: "set_due", task: refOf(a), due: null }])).toEqual({ due: null, due_time: null, due_value: null });
    expect(patchOf(a, [{ kind: "set_title", task: refOf(a), title: "x" }])).toBeNull();
    // An op the row can't show makes the whole write wait for the core.
    expect(patchOf(a, [complete(a), { kind: "delete_task", task: refOf(a) }])).toBeNull();
    expect(patchOf(a, [])).toBeNull();
  });

  it("R-3.1.66: a status picked on a done or cancelled task shows it reopened", () => {
    for (const status of ["done", "cancelled"] as const) {
      const closed = { ...a, status };
      expect(patchOf(closed, [{ kind: "set_status", task: refOf(closed), status: "Waiting" }])).toEqual({ status: "open", status_name: "Waiting" });
    }
  });

  it("R-3.1.66: no status picked on a done or cancelled task shows it reopened too", () => {
    for (const status of ["done", "cancelled"] as const) {
      const closed = { ...a, status };
      expect(patchOf(closed, [{ kind: "set_status", task: refOf(closed), status: null }])).toEqual({ status: "open", status_name: null });
    }
  });

  it("R-3.1.62, R-3.6.14: rescheduling a timed task shows only the new day; its time stays", () => {
    const timed = { ...a, due: "2026-11-28" as PlainDate, due_time: "15:00", due_value: "2026-11-28T14:00Z" as DateValueText };
    expect(patchOf(timed, [{ kind: "set_due", task: refOf(timed), due: "2026-12-10" as PlainDate }])).toEqual({ due: "2026-12-10" });
  });

  it("R-3.1.47: a recurring task's tick shows once written (its next instance takes the line)", () => {
    const every = { ...a, recurring: true };
    expect(patchOf(every, [complete(every)])).toBeNull();
  });
});

describe("R-3.6.154: useOptimisticRows", () => {
  it("shows a write on its row at once, and only on it, keeping the other rows' objects", () => {
    const { result } = list([a, b]);
    act(() => {
      result.current.optimism.begin(a, [complete(a)]);
    });
    expect(result.current.rows[0]?.status).toBe("done");
    expect(result.current.rows[1]).toBe(b);
  });

  it("takes a failed write back: the row is as the core has it", () => {
    const { result } = list([a, b]);
    let end: ((ok: boolean) => void) | null = null;
    act(() => {
      end = result.current.optimism.begin(a, [complete(a)]);
    });
    expect(result.current.rows[0]?.status).toBe("done");
    act(() => {
      end?.(false);
    });
    expect(result.current.rows[0]).toBe(a);
  });

  it("keeps showing a write while a reload that raced it answers with the row as it was", () => {
    const { result, rerender } = list([a, b]);
    let end: ((ok: boolean) => void) | null = null;
    act(() => {
      end = result.current.optimism.begin(a, [complete(a)]);
    });
    // A reload started before the write lands while the write is out.
    rerender({ rows: [{ ...a }, { ...b }] });
    expect(result.current.rows[0]?.status).toBe("done");
    act(() => {
      end?.(true);
    });
    // And one more after the write, still from before it.
    rerender({ rows: [{ ...a }, { ...b }] });
    expect(result.current.rows[0]?.status).toBe("done");
    // The reload after the write shows it: the core's row is shown, the write's change no longer laid over it.
    const done = { ...a, status: "done" as const, status_name: null };
    rerender({ rows: [done, b] });
    expect(result.current.rows[0]).toBe(done);
  });

  it("believes the core after two reloads that don't show a write that went through", () => {
    const { result, rerender } = list([a]);
    act(() => {
      result.current.optimism.begin(a, [complete(a)])?.(true);
    });
    rerender({ rows: [{ ...a }] });
    expect(result.current.rows[0]?.status).toBe("done");
    const again = { ...a };
    rerender({ rows: [again] });
    expect(result.current.rows[0]).toBe(again);
  });

  it("drops a write's change when its row left the list", () => {
    const { result, rerender } = list([a, b]);
    act(() => {
      result.current.optimism.begin(a, [complete(a)])?.(true);
    });
    rerender({ rows: [b] });
    rerender({ rows: [a, b] });
    expect(result.current.rows[0]).toBe(a);
  });

  it("shows the latest of two writes on one row; the first one's answer doesn't take the second back", () => {
    const { result } = list([a]);
    let first: ((ok: boolean) => void) | null = null;
    act(() => {
      first = result.current.optimism.begin(a, [{ kind: "set_priority", task: refOf(a), priority: "high" }]);
      result.current.optimism.begin(a, [{ kind: "set_priority", task: refOf(a), priority: "low" }]);
    });
    expect(result.current.rows[0]?.priority).toBe("low");
    act(() => {
      first?.(false);
    });
    expect(result.current.rows[0]?.priority).toBe("low");
  });

  it("keeps a write on its task when a line is inserted above it (R-3.1.47's next instance, an outside edit)", () => {
    const { result, rerender } = list([a, b]);
    act(() => {
      result.current.optimism.begin(a, [{ kind: "set_priority", task: refOf(a), priority: "high" }])?.(true);
    });
    // A new task now holds a's line; a is one line below, not yet showing the write.
    const inserted = task("Next", { line: a.line });
    const moved = { ...a, line: a.line + 1 };
    rerender({ rows: [inserted, moved, b] });
    expect(result.current.rows[0]).toBe(inserted);
    expect(result.current.rows[1]?.priority).toBe("high");
  });

  it("R-3.1.47: ticking a recurring task never shows its next instance as done", () => {
    const every = { ...a, recurring: true };
    const { result, rerender } = list([every, b]);
    act(() => {
      expect(result.current.optimism.begin(every, [complete(every)])).toBeNull();
    });
    expect(result.current.rows[0]).toBe(every);
    // After the write: the open next instance above, the done task one line below.
    const next = task("A", { line: every.line, recurring: true });
    const done = { ...every, line: every.line + 1, status: "done" as const };
    rerender({ rows: [next, done, b] });
    expect(result.current.rows[0]).toBe(next);
    expect(result.current.rows[1]).toBe(done);
  });

  it("R-3.6.14: a rescheduled timed task keeps showing its time before and after the reload", () => {
    const timed = { ...a, due: "2026-11-28" as PlainDate, due_time: "15:00", due_value: "2026-11-28T14:00Z" as DateValueText };
    const { result, rerender } = list([timed]);
    act(() => {
      result.current.optimism.begin(timed, [{ kind: "set_due", task: refOf(timed), due: "2026-12-10" as PlainDate }])?.(true);
    });
    expect(result.current.rows[0]).toMatchObject({ due: "2026-12-10", due_time: "15:00" });
    const written = { ...timed, due: "2026-12-10" as PlainDate, due_value: "2026-12-10T14:00Z" as DateValueText };
    rerender({ rows: [written] });
    expect(result.current.rows[0]).toBe(written);
  });

  it("asks nothing of a write it can't show, and keeps the rows as they are", () => {
    const { result } = list([a]);
    act(() => {
      expect(result.current.optimism.begin(a, [{ kind: "set_title", task: refOf(a), title: "B" }])).toBeNull();
    });
    expect(result.current.rows[0]).toBe(a);
  });
});

describe("R-3.6.154: afterPaint", () => {
  it("resolves after two frames, or after PAINT_WAIT_MS when no frame comes (a hidden page)", async () => {
    vi.useFakeTimers();
    try {
      const frames: FrameRequestCallback[] = [];
      vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
      let painted = false;
      void afterPaint().then(() => {
        painted = true;
      });
      // One frame came: not yet (WebKit may not have shown it).
      frames[0]?.(0);
      await vi.advanceTimersByTimeAsync(1);
      expect(painted).toBe(false);
      // The next frame began: after the task that follows it.
      frames[1]?.(16);
      await vi.advanceTimersByTimeAsync(1);
      expect(painted).toBe(true);
      // No frame ever comes: the write goes all the same.
      let waited = false;
      void afterPaint().then(() => {
        waited = true;
      });
      await vi.advanceTimersByTimeAsync(PAINT_WAIT_MS - 1);
      expect(waited).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      expect(waited).toBe(true);
    } finally {
      vi.unstubAllGlobals();
      vi.useRealTimers();
    }
  });
});
