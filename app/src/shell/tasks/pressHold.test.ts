// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.47: the narrow rows' layout held while the pointer is down (./pressHold.ts).
import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { resizeWindow } from "../../test/setup";
import { usePressHold } from "./pressHold";

// The hold is for the narrow rows only (R-3.6.154; decision
// 2026-12-04-task-rows-are-memoised-the-list-hands-them-stable-handlers): these run at a phone's
// width, where it applies; the setup puts a desktop's width back after each test.
beforeEach(() => {
  resizeWindow(390);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("R-3.6.154: usePressHold at a desktop's width", () => {
  it("holds nothing: no row's layout moves there, so a press changes no row", () => {
    resizeWindow(1440);
    const { result } = renderHook(() => usePressHold());
    const before = result.current.holdOf;
    act(() => {
      result.current.press(["task-a"]);
    });
    expect(result.current.holdOf("task-a")).toBeUndefined();
    expect(result.current.holdOf("task-b")).toBeUndefined();
    // Nothing set: the rows' prop stays the same function, so memoised rows don't render again.
    expect(result.current.holdOf).toBe(before);
  });
});

describe("R-3.6.47: usePressHold", () => {
  it("holds nothing until a press; during one, the rows that had their line hold it and the rest are off", () => {
    const { result } = renderHook(() => usePressHold());
    expect(result.current.holdOf("task-a")).toBeUndefined();
    act(() => {
      result.current.press(["task-a"]);
    });
    expect(result.current.holdOf("task-a")).toBe("line");
    expect(result.current.holdOf("task-b")).toBe("off");
  });

  it("ends after mouseup, on a later task, so the click that follows still finds the held layout", () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => usePressHold());
    act(() => {
      result.current.press(["task-a"]);
    });
    act(() => {
      window.dispatchEvent(new MouseEvent("mouseup"));
    });
    expect(result.current.holdOf("task-a")).toBe("line");
    act(() => {
      vi.runAllTimers();
    });
    expect(result.current.holdOf("task-a")).toBeUndefined();
  });

  it.each(["dragend", "pointercancel", "blur"])("ends after %s too (a press that never gets its mouseup)", (name) => {
    vi.useFakeTimers();
    const { result } = renderHook(() => usePressHold());
    act(() => {
      result.current.press([]);
    });
    act(() => {
      window.dispatchEvent(new Event(name));
      vi.runAllTimers();
    });
    expect(result.current.holdOf("task-a")).toBeUndefined();
  });

  it("keeps holding when focus moves between elements during the press; only the window's own blur ends it", () => {
    // Regression: the capturing window listener took every element's blur, so the focus the
    // mousedown itself moves (from a row's button to the list) ended the hold before mouseup.
    vi.useFakeTimers();
    const button = document.createElement("button");
    document.body.append(button);
    button.focus();
    const { result } = renderHook(() => usePressHold());
    act(() => {
      result.current.press(["task-a"]);
    });
    act(() => {
      button.blur();
      button.dispatchEvent(new FocusEvent("blur"));
      vi.runAllTimers();
    });
    expect(result.current.holdOf("task-a")).toBe("line");
    act(() => {
      window.dispatchEvent(new FocusEvent("blur"));
      vi.runAllTimers();
    });
    expect(result.current.holdOf("task-a")).toBeUndefined();
    button.remove();
  });

  it("a new press replaces the one before; unmounting leaves no listener or timer behind", () => {
    vi.useFakeTimers();
    const remove = vi.spyOn(window, "removeEventListener");
    const { result, unmount } = renderHook(() => usePressHold());
    act(() => {
      result.current.press(["task-a"]);
    });
    act(() => {
      result.current.press(["task-b"]);
    });
    expect(result.current.holdOf("task-a")).toBe("off");
    expect(result.current.holdOf("task-b")).toBe("line");
    unmount();
    expect(remove.mock.calls.filter(([name]) => name === "mouseup")).toHaveLength(2);
    expect(vi.getTimerCount()).toBe(0);
  });
});
