// SPDX-License-Identifier: AGPL-3.0-or-later
// The reusable anchored popover and menu (docs/proposals/visual-tables.md "Built": conventions the
// "Lists → tasks" feature reuses), the menu's radio groups and separators, the touch rule and the
// palette's commands for what is focused.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { contextCommands, publishContextCommands, useContextCommands } from "../contextCommands";
import { MenuList } from "../Menu";
import { AnchoredMenu, AnchoredPopover, anchorAt, anchoredPlace, anchorOf, menuHeight, menuPlace } from "./AnchoredPopover";
import { isTouch, LONG_PRESS_MS, onLongPress, TOUCH_MEDIA, useTouch } from "./touch";

describe("an anchored popover", () => {
  it("goes below its anchor, inside the window; above it when only there it fits", () => {
    const viewport = { width: 800, height: 600 };
    expect(anchoredPlace({ left: 100, top: 50, bottom: 70 }, viewport, 200, 300)).toEqual({ left: 100, top: 74 });
    // Moved left to stay in the window.
    expect(anchoredPlace({ left: 750, top: 50, bottom: 70 }, viewport, 200, 100)).toEqual({ left: 596, top: 74 });
    expect(anchoredPlace({ left: 10, top: 500, bottom: 520 }, viewport, 200, 300)).toEqual({ left: 10, bottom: 104 });
  });

  it("takes the focus, closes on Escape giving it back, and on a press outside it and its opener", () => {
    const onClose = vi.fn();
    const opener = document.createElement("button");
    document.body.append(opener);
    render(
      <AnchoredPopover anchor={anchorOf(opener)} label="Size" className="x" width={100} height={100} onClose={onClose} inside={opener}>
        <input aria-label="first" />
        <button type="button" data-autofocus>
          chosen
        </button>
      </AnchoredPopover>,
    );
    expect(screen.getByRole("dialog", { name: "Size" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "chosen" })).toHaveFocus();
    fireEvent.pointerDown(opener);
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.keyDown(screen.getByRole("button", { name: "chosen" }), { key: "Escape" });
    expect(onClose).toHaveBeenLastCalledWith(true);
    fireEvent.pointerDown(document.body);
    expect(onClose).toHaveBeenLastCalledWith(false);
    opener.remove();
  });

  it("leaves the focus where it is when it isn't to take it (a tip beside the text)", () => {
    const field = document.createElement("textarea");
    document.body.append(field);
    field.focus();
    render(
      <AnchoredPopover anchor={anchorOf(field)} label="Make into tasks" className="x" width={100} height={40} onClose={() => undefined} autoFocus={false}>
        <button type="button">Make into tasks (2)</button>
      </AnchoredPopover>,
    );
    expect(screen.getByRole("dialog", { name: "Make into tasks" })).toBeInTheDocument();
    expect(field).toHaveFocus();
    field.remove();
  });

  it("places the app's menu at an anchor", () => {
    const onSelect = vi.fn();
    render(<AnchoredMenu anchor={{ left: 5, top: 5, bottom: 20 }} label="Row actions" items={[{ key: "a", label: "Insert row above", onSelect }]} onClose={() => undefined} />);
    const menu = screen.getByRole("menu", { name: "Row actions" });
    expect(menu.style.top).toBe("24px");
    fireEvent.click(screen.getByRole("menuitem", { name: "Insert row above" }));
    expect(onSelect).toHaveBeenCalled();
  });

  it("places a menu at a point inside the window: shifted left at the right edge, above at the bottom, at the top edge where neither fits (R-3.6.157)", () => {
    const viewport = { width: 800, height: 600 };
    const at = (x: number, y: number) => anchorAt({ x, y });
    expect(menuPlace(at(100, 100), viewport, 200, 150)).toEqual({ left: 100, top: 104 });
    expect(menuPlace(at(790, 100), viewport, 200, 150)).toEqual({ left: 596, top: 104 });
    expect(menuPlace(at(100, 590), viewport, 200, 150)).toEqual({ left: 100, bottom: 14 });
    // 500 px tall at the window's middle: neither below (296 px) nor above (296 px) holds it.
    expect(menuPlace(at(100, 300), viewport, 200, 500)).toEqual({ left: 100, top: 96 });
    // Taller than the window: its top at the window's top edge.
    expect(menuPlace(at(100, 300), viewport, 200, 900)).toEqual({ left: 100, top: 4 });
  });

  it("is placed again by the size it was drawn at, so a menu wider or taller than expected stays in the window", () => {
    const rect = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return this.getAttribute("role") === "menu" ? ({ width: 400, height: 300, top: 0, left: 0, right: 400, bottom: 300, x: 0, y: 0, toJSON: () => ({}) }) : new DOMRect();
    });
    const x = window.innerWidth - 300;
    render(<AnchoredMenu anchor={anchorAt({ x, y: 20 })} label="Wide" items={[{ key: "a", label: "Quite a long label", onSelect: () => undefined }]} onClose={() => undefined} />);
    const menu = screen.getByRole("menu", { name: "Wide" });
    // By the expected 220 px it fitted at the pointer; drawn 400 px wide it is moved left.
    expect(menu.style.left).toBe(`${String(window.innerWidth - 400 - 4)}px`);
    expect(menu.style.top).toBe("24px");
    rect.mockRestore();
  });

  it("counts a menu's separators in its height, so near the window's bottom it goes above", () => {
    const items = [
      { key: "a", label: "Insert column left", onSelect: () => undefined },
      { key: "b", label: "Move left", separator: true, onSelect: () => undefined },
      { key: "c", label: "Align left", separator: true, onSelect: () => undefined },
      { key: "d", label: "Delete column", separator: true, onSelect: () => undefined },
    ];
    // 4 items of 34 px, 3 separators of 9 px, 10 px of padding and border.
    expect(menuHeight(items)).toBe(173);
    // 160 px below the anchor: room for the items alone (146 px), not for the separators too.
    const top = window.innerHeight - 160 - 4 - 14;
    render(<AnchoredMenu anchor={{ left: 5, top, bottom: top + 14 }} label="Column actions" items={items} onClose={() => undefined} />);
    const menu = screen.getByRole("menu", { name: "Column actions" });
    expect(menu.style.top).toBe("");
    expect(menu.style.bottom).toBe(`${String(window.innerHeight - top + 4)}px`);
  });
});

describe("the menu's choices among actions", () => {
  it("makes a group's items radio items, the others plain, with separators", () => {
    render(
      <MenuList
        label="Column actions"
        className="menu"
        itemClassName="menu__item"
        onClose={() => undefined}
        items={[
          { key: "left", label: "Insert column left", onSelect: () => undefined },
          { key: "al", label: "Align left", group: "align", checked: false, separator: true, onSelect: () => undefined },
          { key: "an", label: "No alignment", group: "align", checked: true, onSelect: () => undefined },
          { key: "del", label: "Delete column", danger: true, separator: true, onSelect: () => undefined },
        ]}
      />,
    );
    expect(screen.getByRole("menuitem", { name: "Insert column left" })).not.toHaveAttribute("aria-checked");
    expect(screen.getByRole("menuitemradio", { name: "Align left" })).toHaveAttribute("aria-checked", "false");
    expect(screen.getByRole("menuitemradio", { name: "No alignment" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getAllByRole("separator")).toHaveLength(2);
  });
});

describe("the touch rule", () => {
  const media = (matches: boolean) => {
    const listeners = new Set<() => void>();
    const query = { matches, addEventListener: (_: string, l: () => void) => listeners.add(l), removeEventListener: (_: string, l: () => void) => listeners.delete(l) };
    vi.spyOn(window, "matchMedia").mockImplementation((q: string) => {
      expect(q).toBe(TOUCH_MEDIA);
      return query as unknown as MediaQueryList;
    });
    return {
      set(next: boolean) {
        query.matches = next;
        for (const l of listeners) l();
      },
    };
  };

  it("follows the screen having no hover or a coarse pointer", () => {
    const screenMedia = media(false);
    expect(isTouch()).toBe(false);
    const { result } = renderHook(() => useTouch());
    expect(result.current).toBe(false);
    act(() => {
      screenMedia.set(true);
    });
    expect(result.current).toBe(true);
  });

  it("calls a long press held still, swallowing the click after it; a move or a short press is none", () => {
    vi.useFakeTimers();
    try {
      const el = document.createElement("div");
      document.body.append(el);
      const pressed = vi.fn();
      const stop = onLongPress(el, pressed);
      const pointer = (type: string, x = 0, pointerType = "touch") => {
        const event = new MouseEvent(type, { bubbles: true, clientX: x }) as MouseEvent & { pointerType: string };
        Object.defineProperty(event, "pointerType", { value: pointerType });
        el.dispatchEvent(event);
      };
      pointer("pointerdown");
      vi.advanceTimersByTime(LONG_PRESS_MS);
      expect(pressed).toHaveBeenCalledTimes(1);
      const click = new MouseEvent("click", { bubbles: true, cancelable: true });
      el.dispatchEvent(click);
      expect(click.defaultPrevented).toBe(true);
      pointer("pointerdown");
      pointer("pointermove", 40);
      vi.advanceTimersByTime(LONG_PRESS_MS);
      pointer("pointerdown");
      pointer("pointerup");
      vi.advanceTimersByTime(LONG_PRESS_MS);
      pointer("pointerdown", 0, "mouse");
      vi.advanceTimersByTime(LONG_PRESS_MS);
      expect(pressed).toHaveBeenCalledTimes(1);
      stop();
      el.remove();
    } finally {
      vi.useRealTimers();
    }
  });

  it("holds back the browser's own long press, and a long press the browser cancelled swallows no later click", () => {
    vi.useFakeTimers();
    try {
      const el = document.createElement("div");
      document.body.append(el);
      const pressed = vi.fn();
      const stop = onLongPress(el, pressed);
      const pointer = (type: string, pointerType = "touch") => {
        const event = new MouseEvent(type, { bubbles: true }) as MouseEvent & { pointerType: string };
        Object.defineProperty(event, "pointerType", { value: pointerType });
        el.dispatchEvent(event);
      };
      const menu = () => {
        const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
        el.dispatchEvent(event);
        return event.defaultPrevented;
      };
      const click = () => {
        const event = new MouseEvent("click", { bubbles: true, cancelable: true });
        el.dispatchEvent(event);
        return event.defaultPrevented;
      };
      // While a touch is held, and after its long press: no context menu of the browser's.
      pointer("pointerdown");
      expect(menu()).toBe(true);
      vi.advanceTimersByTime(LONG_PRESS_MS);
      expect(pressed).toHaveBeenCalledTimes(1);
      expect(menu()).toBe(true);
      // The browser cancels the pointer: no click follows, and a later one is a click.
      pointer("pointercancel");
      expect(click()).toBe(false);
      // A long press, then a mouse's press and click on a hybrid device: the click is one.
      pointer("pointerdown");
      vi.advanceTimersByTime(LONG_PRESS_MS);
      expect(pressed).toHaveBeenCalledTimes(2);
      pointer("pointerdown", "mouse");
      expect(click()).toBe(false);
      // A right-click with a mouse keeps its menu.
      expect(menu()).toBe(false);
      stop();
      el.remove();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("the palette's commands for what is focused", () => {
  it("lists what each owner publishes, a later owner's command winning its id, and withdraws them", () => {
    const run = () => undefined;
    const { result } = renderHook(() => useContextCommands());
    act(() => {
      publishContextCommands("a", [{ id: "x", group: "actions", label: "From a", run }]);
      publishContextCommands("b", [{ id: "x", group: "actions", label: "From b", run }, { id: "y", group: "actions", label: "Y", run }]);
    });
    expect(result.current.map((c) => c.label)).toEqual(["From b", "Y"]);
    act(() => {
      publishContextCommands("b", null);
    });
    expect(result.current.map((c) => c.label)).toEqual(["From a"]);
    act(() => {
      publishContextCommands("a", []);
    });
    expect(contextCommands()).toEqual([]);
    // Withdrawing what was never published changes nothing.
    publishContextCommands("c", null);
    expect(contextCommands()).toEqual([]);
  });
});
