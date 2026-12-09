// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.154: a burst of outside changes (an agent writing many files, a sync) is taken in at once
// and then at most every 100 ms: the app state wires the core's change events through the
// coalescer (./coalesce.ts), so a list reloads once for the first and once for the rest.
import { act } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { NotePath } from "../core/types";
import { createFakeCore, VAULT } from "../test/fakeCore";
import { ready, renderApp } from "../test/render";
import { settle } from "../test/settle";

afterEach(() => {
  vi.useRealTimers();
  window.location.hash = "";
});

/** The app at Today over the fake core, settled; `asked` counts its Today list's loads. */
async function start() {
  const core = createFakeCore({ vaults: [VAULT] });
  const spy = vi.spyOn(core, "queryTasks");
  window.location.hash = "#/today";
  const view = renderApp({ core });
  await ready();
  await settle();
  // From here the test drives the clock: the coalescer's window is a timer.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const burst = (n: number) => {
    act(() => {
      for (let i = 0; i < n; i += 1) core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: [`Agent ${String(i)}.md` as NotePath] });
    });
  };
  const advance = async (ms: number) => {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(ms);
    });
  };
  await advance(0);
  return { core, view, asked: () => spy.mock.calls.length, burst, advance };
}

describe("R-3.6.154: a burst of outside changes", () => {
  it("reloads a list once at once and once more at the end of the 100 ms window", async () => {
    const { asked, burst, advance } = await start();
    const before = asked();
    expect(before).toBeGreaterThan(0);
    burst(20);
    await advance(0);
    expect(asked()).toBe(before + 1);
    await advance(99);
    expect(asked()).toBe(before + 1);
    await advance(1);
    expect(asked()).toBe(before + 2);
    // A quiet window after it: nothing more, and the next change is taken in at once again.
    await advance(200);
    expect(asked()).toBe(before + 2);
    burst(1);
    await advance(0);
    expect(asked()).toBe(before + 3);
  });

  it("leaves nothing waiting once the app is gone", async () => {
    const { view, burst, advance } = await start();
    burst(5);
    await advance(0);
    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
