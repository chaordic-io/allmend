// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.97: the preview card's triggers in the editor: 250 ms of hover on a chip or of the cursor
// resting in or beside a link asks for it, leaving says so, Escape closes it, Mod+Enter opens the
// link at the cursor and does what it did elsewhere.
import { EditorSelection } from "@codemirror/state";
import { type EditorView, runScopeHandlers } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { liveEditor } from "../../test/liveEditor";
import { NO_HOOKS } from "../../test/previewHooks";
import { CARD_DELAY_MS, linkCard, type LinkCardHooks } from "./linkCard";
import { linkAt } from "./livePreview";

const views: EditorView[] = [];
beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
  vi.useRealTimers();
});

const TEXT = "See [[Plan]] and [[Budget]] here.\nNext line.\n";
const at = (s: string) => TEXT.indexOf(s);

function setup(cursor = TEXT.length, closes = false) {
  const hooks = { show: vi.fn(), leave: vi.fn(), close: vi.fn(() => closes), open: vi.fn() } satisfies LinkCardHooks;
  const view = liveEditor(views, TEXT, cursor, NO_HOOKS, linkCard(hooks));
  view.focus();
  // jsdom lays nothing out: a position's box is made up, as a browser would measure it.
  vi.spyOn(view, "coordsAtPos").mockImplementation((pos) => ({ left: pos, right: pos + 1, top: 10, bottom: 20 }));
  return { view, hooks };
}

// Mod is Ctrl off a Mac, as jsdom's platform is.
const key = (view: EditorView, k: string, mod = false) => runScopeHandlers(view, new KeyboardEvent("keydown", { key: k, ctrlKey: mod }), "editor");

describe("R-3.6.97: the card's triggers", () => {
  it("finds the link the cursor is inside or beside, the one it is inside first", () => {
    const { view } = setup();
    expect(linkAt(view.state, at("[[Plan]]") + 3)?.link.target).toBe("Plan");
    expect(linkAt(view.state, at("[[Plan]]"))?.link.target).toBe("Plan");
    expect(linkAt(view.state, at(" and"))?.link.target).toBe("Plan");
    expect(linkAt(view.state, at("and"))).toBeNull();
  });

  it("waits 250 ms before a card (R-3.6.97, assumed 2026-12-04, not confirmed; was 400 ms)", () => {
    expect(CARD_DELAY_MS).toBe(250);
  });

  it("asks for the card after the cursor rests CARD_DELAY_MS on a link, once per link, and says when it leaves", () => {
    const { view, hooks } = setup();
    view.dispatch({ selection: EditorSelection.cursor(at("[[Plan]]") + 2) });
    vi.advanceTimersByTime(CARD_DELAY_MS - 1);
    expect(hooks.show).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(hooks.show).toHaveBeenCalledTimes(1);
    expect(hooks.show.mock.calls[0]?.[0]).toMatchObject({ target: "Plan" });
    expect(hooks.show.mock.calls[0]?.[2]).toBe("cursor");
    // Placed below the link's start.
    expect(hooks.show.mock.calls[0]?.[1]).toEqual({ left: at("[[Plan]]"), top: 10, bottom: 20 });
    // Moving inside the same link asks nothing more.
    view.dispatch({ selection: EditorSelection.cursor(at("[[Plan]]") + 4) });
    vi.advanceTimersByTime(CARD_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(1);
    // Leaving it says so; a cursor that passes another link quickly asks for nothing.
    view.dispatch({ selection: EditorSelection.cursor(at("[[Budget]]") + 2) });
    expect(hooks.leave).toHaveBeenCalledWith("cursor");
    view.dispatch({ selection: EditorSelection.cursor(at("Next")) });
    vi.advanceTimersByTime(CARD_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(1);
  });

  it("asks for the card after 400 ms of hover on a chip, and says when the pointer leaves it", () => {
    const { view, hooks } = setup();
    const chip = view.dom.querySelector<HTMLElement>('.cm-link-chip[data-target="Budget"]');
    if (chip === null) throw new Error("no chip");
    chip.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    vi.advanceTimersByTime(CARD_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(1);
    expect(hooks.show.mock.calls[0]?.[0]).toMatchObject({ target: "Budget" });
    expect(hooks.show.mock.calls[0]?.[2]).toBe("hover");
    chip.dispatchEvent(new MouseEvent("mouseout", { bubbles: true }));
    expect(hooks.leave).toHaveBeenCalledWith("hover");
    // A pointer that passes over a chip without stopping asks for nothing.
    chip.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    chip.dispatchEvent(new MouseEvent("mouseout", { bubbles: true }));
    vi.advanceTimersByTime(CARD_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(1);
  });

  it("opens the link at the cursor on Mod+Enter; off a link Mod+Enter does what it did", () => {
    const { view, hooks } = setup(at("[[Budget]]") + 3);
    expect(key(view, "Enter", true)).toBe(true);
    expect(hooks.open).toHaveBeenCalledWith(expect.objectContaining({ target: "Budget" }));
    view.dispatch({ selection: EditorSelection.cursor(at("Next")) });
    expect(key(view, "Enter", true)).toBe(false);
    expect(hooks.open).toHaveBeenCalledTimes(1);
  });

  it("closes the card on Escape, and leaves Escape alone when none is open", () => {
    expect(key(setup(0, true).view, "Escape")).toBe(true);
    expect(key(setup(0, false).view, "Escape")).toBe(false);
  });
});
