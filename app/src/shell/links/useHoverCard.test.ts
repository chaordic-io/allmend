// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LinkRef } from "../../core/types";
import { CARD_DELAY_MS } from "../editor/linkCard";
import { CARD_LEAVE_MS, useHoverCard } from "./useHoverCard";

const LINK: LinkRef = { kind: "note", syntax: "wiki", target: "Plan" };

function chip(): HTMLElement {
  const element = document.createElement("span");
  document.body.append(element);
  return element;
}

describe("R-3.6.97: when the preview card shows and goes (WCAG 1.4.13)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    document.body.replaceChildren();
  });

  it("shows after a hover's pause, and not when the pointer left before it", () => {
    const { result } = renderHook(() => useHoverCard<"hover">());
    const element = chip();
    act(() => {
      result.current.hover(LINK, element, "hover");
      vi.advanceTimersByTime(CARD_DELAY_MS - 1);
    });
    expect(result.current.card).toBeNull();
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(result.current.card).toMatchObject({ link: LINK, source: "hover" });
    act(() => {
      result.current.setCard(null);
      result.current.hover(LINK, element, "hover");
      result.current.leave("hover");
      vi.advanceTimersByTime(CARD_DELAY_MS * 2);
    });
    expect(result.current.card).toBeNull();
  });

  it("stays while the pointer is over the card, and goes a moment after it left", () => {
    const { result } = renderHook(() => useHoverCard<"hover">());
    act(() => {
      result.current.hover(LINK, chip(), "hover");
      vi.advanceTimersByTime(CARD_DELAY_MS);
      result.current.leave("hover");
      result.current.pointer(true);
      vi.advanceTimersByTime(CARD_LEAVE_MS * 2);
    });
    expect(result.current.card).not.toBeNull();
    act(() => {
      result.current.pointer(false);
      vi.advanceTimersByTime(CARD_LEAVE_MS);
    });
    expect(result.current.card).toBeNull();
  });

  it("goes only for what showed it, on Escape, and on a scroll", () => {
    const { result } = renderHook(() => useHoverCard<"hover" | "focus">());
    const anchor = { left: 0, top: 0, bottom: 10 };
    act(() => {
      result.current.setCard({ link: LINK, anchor, source: "focus" });
      result.current.leave("hover");
      vi.advanceTimersByTime(CARD_LEAVE_MS * 2);
    });
    expect(result.current.card).not.toBeNull();
    let closed = false;
    act(() => {
      closed = result.current.close();
    });
    expect(closed).toBe(true);
    expect(result.current.card).toBeNull();
    expect(result.current.close()).toBe(false);
    act(() => {
      result.current.setCard({ link: LINK, anchor, source: "focus" });
    });
    act(() => {
      window.dispatchEvent(new Event("scroll"));
    });
    expect(result.current.card).toBeNull();
  });
});
