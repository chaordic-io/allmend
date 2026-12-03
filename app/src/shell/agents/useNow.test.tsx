// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useNow } from "./useNow";

describe("R-3.6.82: relative times keep up while shown", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("moves on every 30 seconds, and stops once unmounted", () => {
    vi.useFakeTimers();
    vi.setSystemTime(Date.parse("2026-11-30T12:00:00Z"));
    const { result, unmount } = renderHook(() => useNow());
    const start = result.current;
    act(() => {
      vi.advanceTimersByTime(29_999);
    });
    expect(result.current).toBe(start);
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(result.current).toBe(start + 30_000);
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
