// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, render } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { present } from "../../test/render";
import { beginResize, endResize } from "../layout/resizing";
import { useVirtualList } from "./useVirtualList";

// R-3.6.14: the windowed list as the app uses it: inside `.main`, which scrolls (overflow-y: auto),
// with each rendered item measured by a ResizeObserver. jsdom has neither layout nor
// ResizeObserver, so both are given here.

const KEYS = Array.from({ length: 1000 }, (_, i) => `k${String(i)}`);
const ESTIMATE = 50;

function List() {
  const list = useRef<HTMLUListElement>(null);
  const virtual = useVirtualList(list, KEYS, () => ESTIMATE, []);
  return (
    <div data-testid="scroller" style={{ overflowY: "auto" }}>
      <ul ref={list}>
        {virtual.runs.flatMap((run) => [
          <li key={`before:${String(run.start)}`} data-testid="before" style={{ height: run.before }} />,
          ...KEYS.slice(run.start, run.end).map((key) => (
            <li key={key} data-vkey={key} ref={virtual.measure}>
              {key}
            </li>
          )),
        ])}
        <li data-testid="after" style={{ height: virtual.after }} />
      </ul>
    </div>
  );
}

/** A ResizeObserver that reports what the test tells it to. */
class FakeResizeObserver {
  static last: FakeResizeObserver | null = null;
  readonly observed = new Set<Element>();
  readonly callback: ResizeObserverCallback;
  constructor(callback: ResizeObserverCallback) {
    this.callback = callback;
    FakeResizeObserver.last = this;
  }
  observe(el: Element) {
    this.observed.add(el);
  }
  unobserve(el: Element) {
    this.observed.delete(el);
  }
  disconnect() {
    this.observed.clear();
  }
  report(targets: readonly Element[]) {
    this.callback(
      targets.map((target) => ({ target }) as ResizeObserverEntry),
      this,
    );
  }
}

const rect = (top: number, height: number) => DOMRect.fromRect({ x: 0, y: top, width: 600, height });

afterEach(() => {
  vi.unstubAllGlobals();
  FakeResizeObserver.last = null;
});

describe("R-3.6.14: a long list in a scrolling container", () => {
  it("renders the items a scroll of the container brings into view, not the window's", () => {
    const view = render(<List />);
    const scroller = view.getByTestId("scroller");
    const list = present(scroller.querySelector("ul") ?? undefined);
    expect(view.queryByText("k400")).toBeNull();
    // The container's top is 100px down the page and shows 600px; the list has scrolled 20,000px
    // (400 estimated items) up inside it.
    vi.spyOn(scroller, "getBoundingClientRect").mockReturnValue(rect(100, 600));
    Object.defineProperty(scroller, "clientHeight", { configurable: true, value: 600 });
    vi.spyOn(list, "getBoundingClientRect").mockReturnValue(rect(100 - 20_000, 50_000));
    // A scroll of the window is not the list's: nothing changes.
    act(() => {
      fireEvent.scroll(window);
    });
    expect(view.queryByText("k400")).toBeNull();
    act(() => {
      fireEvent.scroll(scroller);
    });
    expect(view.getByText("k400")).toBeInTheDocument();
    expect(view.getByText("k405")).toBeInTheDocument();
    expect(view.queryByText("k0")).toBeNull();
    // The space above stands in for the items before the window, at their estimated heights.
    const before = view.getAllByTestId("before")[0];
    const first = Number(present(view.getAllByText(/^k\d+$/)[0]?.textContent.slice(1)));
    expect(parseFloat(present(before).style.height)).toBe(first * ESTIMATE);
  });

  it("sizes the spacers from measured heights once items are rendered", () => {
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    const view = render(<List />);
    const observer = present(FakeResizeObserver.last ?? undefined);
    const rendered = [...observer.observed];
    expect(rendered.length).toBeGreaterThan(0);
    const after = () => parseFloat(view.getByTestId("after").style.height);
    const shown = () => view.getAllByText(/^k\d+$/).length;
    expect(after()).toBe((KEYS.length - shown()) * ESTIMATE);
    // The first item turns out 80px tall, 30 more than estimated: one item fewer fits the view,
    // and the space after the rendered items is still the estimated rest.
    const firstItem = present(rendered[0]);
    const before = shown();
    vi.spyOn(firstItem, "getBoundingClientRect").mockReturnValue(rect(0, 80));
    act(() => {
      observer.report([firstItem]);
    });
    expect(shown()).toBe(before - 1);
    expect(after()).toBe((KEYS.length - shown()) * ESTIMATE);
    // An item measured while out of the window keeps its height: scrolled past, it counts 80.
    const scroller = view.getByTestId("scroller");
    const list = present(scroller.querySelector("ul") ?? undefined);
    vi.spyOn(scroller, "getBoundingClientRect").mockReturnValue(rect(0, 600));
    Object.defineProperty(scroller, "clientHeight", { configurable: true, value: 600 });
    vi.spyOn(list, "getBoundingClientRect").mockReturnValue(rect(-20_000, 50_000));
    act(() => {
      fireEvent.scroll(scroller);
    });
    const firstShown = Number(present(view.getAllByText(/^k\d+$/)[0]?.textContent.slice(1)));
    expect(parseFloat(present(view.getAllByTestId("before")[0]).style.height)).toBe(firstShown * ESTIMATE + 30);
  });

  it("measures rows whose height changed during a resize handle's drag once, when it ends (R-3.6.107)", () => {
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    const view = render(<List />);
    const observer = present(FakeResizeObserver.last ?? undefined);
    const [first, second] = [...observer.observed];
    const shown = () => view.getAllByText(/^k\d+$/).length;
    const before = shown();
    const height = vi.fn(() => rect(0, 80));
    vi.spyOn(present(first), "getBoundingClientRect").mockImplementation(height);
    vi.spyOn(present(second), "getBoundingClientRect").mockImplementation(height);
    beginResize();
    // Reported on every frame of the drag: nothing is measured, nothing drawn again.
    act(() => {
      for (let frame = 0; frame < 10; frame++) observer.report([present(first), present(second)]);
    });
    expect(height).not.toHaveBeenCalled();
    expect(shown()).toBe(before);
    act(() => {
      endResize();
    });
    // Once, at the end: each row measured once; two rows 30 px taller than estimated leave room for one item fewer.
    expect(height).toHaveBeenCalledTimes(2);
    expect(shown()).toBe(before - 1);
  });
});
