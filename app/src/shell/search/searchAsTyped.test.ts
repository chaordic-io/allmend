// SPDX-License-Identifier: AGPL-3.0-or-later
// Search as it is typed, no fixed pause (./searchAsTyped.ts; R-3.6.154, assumed 2026-12-04, not confirmed).
import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useSearchAsTyped } from "./searchAsTyped";

describe("useSearchAsTyped", () => {
  it("searches each text at once while no search is running: no pause after the typing", () => {
    const { result, rerender } = renderHook(({ text }) => useSearchAsTyped(text), { initialProps: { text: "" } });
    rerender({ text: "l" });
    expect(result.current.settled).toBe("l");
    rerender({ text: "la" });
    expect(result.current.settled).toBe("la");
  });

  it("while a search runs, waits for it, then searches the text as it is then: one search at a time", () => {
    const { result, rerender } = renderHook(({ text }) => useSearchAsTyped(text), { initialProps: { text: "l" } });
    // The search for "l" is running.
    act(() => {
      result.current.answered(false);
    });
    rerender({ text: "la" });
    rerender({ text: "lan" });
    expect(result.current.settled).toBe("l");
    // It answered: the latest text is searched, the ones typed meanwhile never.
    act(() => {
      result.current.answered(true);
    });
    expect(result.current.settled).toBe("lan");
  });

  it("keeps the same function to say a search answered, so the effect that calls it runs once per answer", () => {
    const { result, rerender } = renderHook(({ text }) => useSearchAsTyped(text), { initialProps: { text: "" } });
    const first = result.current.answered;
    rerender({ text: "x" });
    expect(result.current.answered).toBe(first);
  });
});
