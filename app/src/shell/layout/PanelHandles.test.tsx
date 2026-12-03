// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.150, R-3.6.151: the handles on the sidebar's edge and on the note's side panel's edge —
// the keys, the limits, the pointer (once per frame), the double click, and the width kept per
// device; and their place in the stylesheet.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import fc from "fast-check";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../../i18n/I18nProvider";
import en from "../../i18n/locales/en-US.json";
import { cssMedia, cssRule } from "../../test/css";
import { settle } from "../../test/settle";
import { createDemoCore } from "../../test/demoData";
import { renderApp } from "../../test/render";
import { media } from "../../test/setup";
import { NoteSideHandle, SidebarHandle } from "./PanelHandles";
import { beginResize, endResize } from "./resizing";
import { clampWidth, defaultWidth, keptWidth, NOTE_GAP, NOTE_TEXT_MIN, PANEL_KEYS, PANEL_LIMITS, panelBounds, parseWidth, restoreWidths, setWidth, type Panel } from "./panelWidths";

const nextFrame = () =>
  act(
    () =>
      new Promise<void>((resolve) => {
        requestAnimationFrame(() => {
          resolve();
        });
      }),
  );

function setWindowWidth(width: number): void {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
}

/** The handle in a parent standing for `.app` (the sidebar's) or `.note` (the side panel's). */
async function renderHandle(which: "sidebar" | "noteSide") {
  const view = render(
    <I18nProvider languages={["en-US"]}>
      <div className={which === "sidebar" ? "app" : "note"}>{which === "sidebar" ? <SidebarHandle /> : <NoteSideHandle />}</div>
    </I18nProvider>,
  );
  await settle();
  const handle = screen.getByRole("separator", { name: which === "sidebar" ? en["pane.resizeSidebar"] : en["pane.resizeSide"] });
  const parent = handle.parentElement;
  if (parent === null) throw new Error("no parent");
  return { view, handle, parent };
}

/** Lays the note out `width` px wide at `left` in a window `windowWidth` wide, and says the window changed. */
function layOutNote(note: HTMLElement, left: number, width: number, windowWidth: number): void {
  note.getBoundingClientRect = () => new DOMRect(left, 0, width, 2000);
  setWindowWidth(windowWidth);
  act(() => {
    window.dispatchEvent(new Event("resize"));
  });
}

const variable = (panel: Panel) => document.documentElement.style.getPropertyValue(panel === "sidebar" ? "--sidebar-width" : "--note-side-width");

beforeEach(() => {
  setWindowWidth(1440);
  restoreWidths();
});

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  restoreWidths();
});

describe("R-3.6.150, R-3.6.151: the panels' widths", () => {
  it("keeps each panel within its limits: at least 200 px, at most a share of the window and a ceiling", () => {
    expect(panelBounds("sidebar", 1440)).toEqual({ min: 200, max: 480 });
    expect(panelBounds("sidebar", 1000)).toEqual({ min: 200, max: 400 });
    expect(panelBounds("noteSide", 1440)).toEqual({ min: 200, max: 504 });
    expect(panelBounds("noteSide", 2000)).toEqual({ min: 200, max: 600 });
    // A window too small for the share still allows the least width.
    expect(panelBounds("sidebar", 300)).toEqual({ min: 200, max: 200 });
    expect(clampWidth("sidebar", Number.NaN, 1440)).toBe(260);
    expect(defaultWidth("sidebar", 1000)).toBe(220);
    expect(defaultWidth("noteSide", 1000)).toBe(260);
    fc.assert(
      fc.property(fc.constantFrom<Panel>("sidebar", "noteSide"), fc.double({ noNaN: true }), fc.integer({ min: 320, max: 5000 }), (panel, value, window) => {
        const width = clampWidth(panel, value, window);
        const { min, max } = panelBounds(panel, window);
        expect(Number.isInteger(width)).toBe(true);
        expect(width).toBeGreaterThanOrEqual(min);
        expect(width).toBeLessThanOrEqual(max);
        expect(max).toBeLessThanOrEqual(PANEL_LIMITS[panel].max);
      }),
    );
  });

  it("reads back only a whole number of pixels within the limits; anything else is the default", () => {
    expect(parseWidth("sidebar", "320")).toBe(320);
    for (const stored of [null, "", "abc", "199", "481", "3.5", "-300", "1e3", "00320x"]) expect(parseWidth("sidebar", stored)).toBeNull();
    expect(parseWidth("noteSide", "600")).toBe(600);
    expect(parseWidth("noteSide", "601")).toBeNull();
  });

  it("keeps a width on the device and draws it on the root; the default forgets it", () => {
    setWidth("sidebar", 320);
    expect(window.localStorage.getItem(PANEL_KEYS.sidebar)).toBe("320");
    expect(variable("sidebar")).toBe("320px");
    // At the next start it comes back.
    document.documentElement.style.removeProperty("--sidebar-width");
    restoreWidths();
    expect(keptWidth("sidebar")).toBe(320);
    expect(variable("sidebar")).toBe("320px");
    setWidth("sidebar", null);
    expect(window.localStorage.getItem(PANEL_KEYS.sidebar)).toBeNull();
    expect(variable("sidebar")).toBe("");
  });
});

describe("R-3.6.150: the sidebar's edge", () => {
  it("is a separator with its value and limits in pixels, moved by the arrows, Home and End", async () => {
    const { handle } = await renderHandle("sidebar");
    expect(handle).toHaveAttribute("aria-orientation", "vertical");
    expect(handle).toHaveAttribute("tabindex", "0");
    expect(handle).toHaveAttribute("aria-valuenow", "260");
    expect(handle).toHaveAttribute("aria-valuemin", "200");
    expect(handle).toHaveAttribute("aria-valuemax", "480");
    handle.focus();
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(handle).toHaveAttribute("aria-valuenow", "276");
    expect(window.localStorage.getItem(PANEL_KEYS.sidebar)).toBe("276");
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(handle).toHaveAttribute("aria-valuenow", "244");
    fireEvent.keyDown(handle, { key: "End" });
    expect(handle).toHaveAttribute("aria-valuenow", "480");
    // Never past the limit.
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(handle).toHaveAttribute("aria-valuenow", "480");
    fireEvent.keyDown(handle, { key: "Home" });
    expect(handle).toHaveAttribute("aria-valuenow", "200");
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(handle).toHaveAttribute("aria-valuenow", "200");
    // Other keys are left alone.
    expect(fireEvent.keyDown(handle, { key: "a" })).toBe(true);
    // A double click puts the default back, forgetting the kept width.
    fireEvent.doubleClick(handle);
    expect(handle).toHaveAttribute("aria-valuenow", "260");
    expect(window.localStorage.getItem(PANEL_KEYS.sidebar)).toBeNull();
  });

  it("takes the window's share as its most on a narrower window", async () => {
    setWindowWidth(1000);
    const { handle } = await renderHandle("sidebar");
    expect(handle).toHaveAttribute("aria-valuenow", "220");
    expect(handle).toHaveAttribute("aria-valuemax", "400");
  });

  it("follows the window: its value and most follow a resize, and the next arrow starts from what is drawn", async () => {
    setWidth("sidebar", 480);
    const { handle } = await renderHandle("sidebar");
    expect(handle).toHaveAttribute("aria-valuenow", "480");
    expect(handle).toHaveAttribute("aria-valuemax", "480");
    setWindowWidth(1000);
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(handle).toHaveAttribute("aria-valuenow", "400");
    expect(handle).toHaveAttribute("aria-valuemax", "400");
    handle.focus();
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(handle).toHaveAttribute("aria-valuenow", "384");
  });

  it("follows the pointer once per frame, then keeps the width once, when let go", async () => {
    const { handle, parent } = await renderHandle("sidebar");
    const box = vi.fn(() => new DOMRect(0, 0, 1440, 900));
    parent.getBoundingClientRect = box;
    fireEvent.pointerDown(handle, { button: 0, clientX: 260 });
    expect(document.documentElement).toHaveAttribute("data-resizing");
    fireEvent.pointerMove(window, { clientX: 300 });
    fireEvent.pointerMove(window, { clientX: 340 });
    expect(parent.style.gridTemplateColumns).toBe("");
    await nextFrame();
    expect(parent.style.gridTemplateColumns).toBe("340px minmax(0px, 1fr)");
    expect(handle.style.left).toBe("340px");
    expect(handle).toHaveAttribute("aria-valuenow", "340");
    // Nothing kept until the pointer is let go.
    expect(window.localStorage.getItem(PANEL_KEYS.sidebar)).toBeNull();
    fireEvent.pointerMove(window, { clientX: 900 });
    fireEvent.pointerUp(window);
    expect(box).toHaveBeenCalledTimes(1);
    expect(document.documentElement).not.toHaveAttribute("data-resizing");
    expect(window.localStorage.getItem(PANEL_KEYS.sidebar)).toBe("480");
    expect(variable("sidebar")).toBe("480px");
    // The drag's own styles go: the variable draws it now.
    expect(parent.style.gridTemplateColumns).toBe("");
    expect(handle.style.left).toBe("");
    expect(handle).toHaveAttribute("aria-valuenow", "480");
    // Regression: a pointer between pixels (the handle's centre is at 259.5) kept "359.5", which
    // reads back as no width at the next start. Kept in whole pixels.
    // (The edge is at 480 now, so the drag starts there.)
    fireEvent.pointerDown(handle, { button: 0, clientX: 479.5 });
    fireEvent.pointerMove(window, { clientX: 359.5 });
    fireEvent.pointerUp(window);
    expect(window.localStorage.getItem(PANEL_KEYS.sidebar)).toBe("360");
    expect(parseWidth("sidebar", window.localStorage.getItem(PANEL_KEYS.sidebar))).toBe(360);
  });

  it("moves by as much as the pointer, wherever on the handle it was grabbed: the edge never jumps to the pointer", async () => {
    // Regression (web-webkit e2e, 2026-12-03): the width was the pointer's position, so grabbing
    // the 9 px handle off its centre line (or a centre on a half pixel) moved the edge on the first
    // move: a drag of 100 px widened the sidebar by 99.
    const { handle, parent } = await renderHandle("sidebar");
    parent.getBoundingClientRect = () => new DOMRect(0, 0, 1440, 900);
    fireEvent.pointerDown(handle, { button: 0, clientX: 264 });
    fireEvent.pointerMove(window, { clientX: 264 });
    await nextFrame();
    expect(handle).toHaveAttribute("aria-valuenow", "260");
    fireEvent.pointerMove(window, { clientX: 364 });
    fireEvent.pointerUp(window);
    expect(window.localStorage.getItem(PANEL_KEYS.sidebar)).toBe("360");
  });
});

describe("R-3.6.151: the side panel's edge", () => {
  it("grows the panel with ArrowLeft and narrows it with ArrowRight; Home and End are its least and most", async () => {
    const { handle } = await renderHandle("noteSide");
    expect(handle).toHaveAttribute("aria-valuenow", "260");
    expect(handle).toHaveAttribute("aria-valuemax", "504");
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(handle).toHaveAttribute("aria-valuenow", "276");
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(handle).toHaveAttribute("aria-valuenow", "244");
    expect(window.localStorage.getItem(PANEL_KEYS.noteSide)).toBe("244");
    fireEvent.keyDown(handle, { key: "End" });
    expect(handle).toHaveAttribute("aria-valuenow", "504");
    fireEvent.keyDown(handle, { key: "Home" });
    expect(handle).toHaveAttribute("aria-valuenow", "200");
    fireEvent.doubleClick(handle);
    expect(handle).toHaveAttribute("aria-valuenow", "260");
    expect(window.localStorage.getItem(PANEL_KEYS.noteSide)).toBeNull();
  });

  it("is dragged left to widen the panel, measured from the note's right edge", async () => {
    const { handle, parent } = await renderHandle("noteSide");
    parent.getBoundingClientRect = () => new DOMRect(300, 0, 1000, 2000);
    fireEvent.pointerDown(handle, { button: 0, clientX: 1024 });
    // The panel is right of the handle's middle: the note's right edge, less the pointer, less half the gap.
    fireEvent.pointerMove(window, { clientX: 900 });
    await nextFrame();
    expect(parent.style.gridTemplateColumns).toBe("minmax(0px, 1fr) auto 384px");
    expect(handle).toHaveAttribute("aria-valuenow", "384");
    fireEvent.pointerUp(window);
    expect(window.localStorage.getItem(PANEL_KEYS.noteSide)).toBe("384");
    expect(variable("noteSide")).toBe("384px");
    expect(parent.style.gridTemplateColumns).toBe("");
  });

  it("leaves the note's text room: its most shrinks with the note, never below its least (review question app-ui#1)", async () => {
    // A note 900 px wide leaves 900 - 32 - 360 = 508 px, more than the window's share (504).
    expect(panelBounds("noteSide", 1440, 900)).toEqual({ min: 200, max: 504 });
    expect(panelBounds("noteSide", 1440, 700)).toEqual({ min: 200, max: 308 });
    // Not even the least fits: the least it stays (below 1,100 px the panel goes under the note).
    expect(panelBounds("noteSide", 1440, 500)).toEqual({ min: 200, max: 200 });
    // The sidebar has no such room.
    expect(panelBounds("sidebar", 1440, 300)).toEqual({ min: 200, max: 480 });
    fc.assert(
      fc.property(fc.integer({ min: 1100, max: 5000 }), fc.integer({ min: 1, max: 5000 }), (window, room) => {
        const { min, max } = panelBounds("noteSide", window, room);
        expect(max).toBeGreaterThanOrEqual(min);
        expect(min).toBe(200);
        expect(max).toBeLessThanOrEqual(panelBounds("noteSide", window).max);
        if (max > min) expect(room - NOTE_GAP - max).toBeGreaterThanOrEqual(NOTE_TEXT_MIN);
      }),
    );

    setWidth("noteSide", 480);
    const { handle, parent } = await renderHandle("noteSide");
    // jsdom lays nothing out: a note with no width is limited by the window alone.
    expect(handle).toHaveAttribute("aria-valuemax", "504");
    expect(handle).toHaveAttribute("aria-valuenow", "480");
    // The note is 700 px wide (a wide sidebar): the panel's most is what leaves the text 360 px.
    parent.getBoundingClientRect = () => new DOMRect(500, 0, 700, 2000);
    setWindowWidth(1439);
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(handle).toHaveAttribute("aria-valuemax", "308");
    expect(handle).toHaveAttribute("aria-valuenow", "308");
    handle.focus();
    // End and ArrowLeft at the most change nothing drawn, so nothing kept either: the kept 480
    // comes back when there is room again (R-3.6.151, "comes back when there is room again"; the
    // earlier expectation of 308 here threw that width away).
    fireEvent.keyDown(handle, { key: "End" });
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(window.localStorage.getItem(PANEL_KEYS.noteSide)).toBe("480");
    expect(handle).toHaveAttribute("aria-valuenow", "308");
    // With room again (a narrower sidebar), the kept 480 is back.
    layOutNote(parent, 300, 900, 1437);
    expect(handle).toHaveAttribute("aria-valuenow", "480");
    layOutNote(parent, 500, 700, 1439);
    expect(handle).toHaveAttribute("aria-valuenow", "308");
    // A key that does move it keeps what is drawn.
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(window.localStorage.getItem(PANEL_KEYS.noteSide)).toBe("292");
    // A drag stops there too.
    fireEvent.pointerDown(handle, { button: 0, clientX: 860 });
    fireEvent.pointerMove(window, { clientX: 520 });
    await nextFrame();
    expect(parent.style.gridTemplateColumns).toBe("minmax(0px, 1fr) auto 308px");
    fireEvent.pointerUp(window);
    // A note too narrow even for the least: the least.
    parent.getBoundingClientRect = () => new DOMRect(500, 0, 500, 2000);
    setWindowWidth(1438);
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(handle).toHaveAttribute("aria-valuemax", "200");
    expect(handle).toHaveAttribute("aria-valuenow", "200");
  });

  it("follows the note's width as it changes, once a drag has ended", async () => {
    const observers: { callback: ResizeObserverCallback; targets: Element[] }[] = [];
    vi.stubGlobal(
      "ResizeObserver",
      class {
        readonly entry: { callback: ResizeObserverCallback; targets: Element[] };
        constructor(callback: ResizeObserverCallback) {
          this.entry = { callback, targets: [] };
          observers.push(this.entry);
        }
        observe(target: Element) {
          this.entry.targets.push(target);
        }
        disconnect() {
          this.entry.targets = [];
        }
      },
    );
    try {
      const { handle, parent } = await renderHandle("noteSide");
      const observed = observers.find((o) => o.targets.includes(parent));
      if (observed === undefined) throw new Error("the note is not observed");
      const report = () => {
        act(() => {
          observed.callback([], {} as ResizeObserver);
        });
      };
      parent.getBoundingClientRect = () => new DOMRect(500, 0, 700, 2000);
      report();
      expect(handle).toHaveAttribute("aria-valuemax", "308");
      // During another handle's drag (the sidebar's), the change waits for its end.
      beginResize();
      parent.getBoundingClientRect = () => new DOMRect(500, 0, 650, 2000);
      report();
      expect(handle).toHaveAttribute("aria-valuemax", "308");
      act(() => {
        endResize();
      });
      expect(handle).toHaveAttribute("aria-valuemax", "258");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("ends without keeping anything when the pointer never moved", async () => {
    const { handle, parent } = await renderHandle("noteSide");
    parent.getBoundingClientRect = () => new DOMRect(300, 0, 1000, 2000);
    // setPointerCapture refuses an unknown pointer: the drag still works.
    handle.setPointerCapture = () => {
      throw new DOMException("unknown pointer", "NotFoundError");
    };
    fireEvent.pointerDown(handle, { button: 0, clientX: 1024 });
    fireEvent.pointerUp(window);
    fireEvent.pointerUp(window);
    expect(window.localStorage.getItem(PANEL_KEYS.noteSide)).toBeNull();
    expect(document.documentElement).not.toHaveAttribute("data-resizing");
  });
});

describe("R-3.6.150, R-3.6.151: the handles in the app", () => {
  it("restores the widths kept on this device at the start, with the sidebar's edge and the side panel's beside a note", async () => {
    window.localStorage.setItem(PANEL_KEYS.sidebar, "320");
    window.localStorage.setItem(PANEL_KEYS.noteSide, "360");
    window.location.hash = "#/notes/Landing%20page.md";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await screen.findByRole("separator", { name: en["pane.resizeSide"] });
    await settle();
    expect(variable("sidebar")).toBe("320px");
    expect(variable("noteSide")).toBe("360px");
    expect(screen.getByRole("separator", { name: en["pane.resizeSidebar"] })).toHaveAttribute("aria-valuenow", "320");
    expect(screen.getByRole("separator", { name: en["pane.resizeSide"] })).toHaveAttribute("aria-valuenow", "360");
  });

  it("has no sidebar edge on a phone, where the sidebar is a drawer", async () => {
    media.width = 500;
    try {
      window.location.hash = "#/today";
      renderApp({ core: createDemoCore({ conflicts: false }) });
      await screen.findAllByRole("heading", { level: 1 });
      await settle();
      expect(screen.queryByRole("separator", { name: en["pane.resizeSidebar"] })).toBeNull();
    } finally {
      media.width = 1440;
    }
  });
});

describe("R-3.6.150, R-3.6.151: the handles in the stylesheet", () => {
  it("draws each panel through its variable, within the same limits as panelWidths.ts", () => {
    expect(cssRule(".app")).toContain("--sidebar-shown: clamp(200px, var(--sidebar-width), min(480px, 40vw));");
    expect(cssRule(".app")).toContain("grid-template-columns: var(--sidebar-shown) minmax(0, 1fr);");
    expect(cssRule(".sidebar-handle")).toContain("left: var(--sidebar-shown);");
    // The side panel's widest also leaves the note's text NOTE_TEXT_MIN beside the gap (review question app-ui#1).
    expect(cssRule(".note")).toContain("--note-side-shown: clamp(200px, var(--note-side-width, 260px), min(600px, 35vw, 100% - 392px));");
    expect(NOTE_GAP + NOTE_TEXT_MIN).toBe(392);
    expect(cssRule(".note")).toContain("grid-template-columns: minmax(0, 1fr) auto var(--note-side-shown);");
    expect(PANEL_LIMITS.sidebar).toMatchObject({ min: 200, max: 480, share: 0.4 });
    expect(PANEL_LIMITS.noteSide).toMatchObject({ min: 200, max: 600, share: 0.35 });
  });

  it("hides the side panel's edge where the panel is under the note, and the sidebar's in the drawer", () => {
    expect(cssRule(".note__resize", cssMedia("(max-width: 1099px)", ".note__resize"))).toContain("display: none;");
    expect(cssRule(".pane--split .note__resize")).toContain("display: none;");
    expect(cssRule(".sidebar-handle", cssMedia("(max-width: 767px)", ".sidebar-handle"))).toContain("display: none;");
  });
});
