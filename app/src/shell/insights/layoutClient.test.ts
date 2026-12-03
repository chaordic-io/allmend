// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.126: the layout runs in our own worker file; its frames come back to the drawing that
// asked, the last marked done; a cancelled layout sends nothing more; and the worker lays out two
// graphs at once, each to its own end.
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CoreError } from "../../core/errors";
import { settledLayout, type LayoutFrame, type LayoutInput, type LayoutRequest } from "./layout";

const INPUT: LayoutInput = { radii: [10, 6, 6], edges: [[0, 1], [1, 2]], pinned: 0, seed: 5 };

/** Where a worker failure is reported (the platform's client-error port in the app). */
const reports: [CoreError, string][] = [];
const report = (error: CoreError, operation: string) => {
  reports.push([error, operation]);
};

/** A worker that records what it is sent and answers through `answer`. */
class FakeWorker {
  static made: FakeWorker[] = [];
  readonly url: string;
  readonly options: WorkerOptions | undefined;
  readonly sent: LayoutRequest[] = [];
  onmessage: ((event: MessageEvent<LayoutFrame>) => void) | null = null;
  onerror: ((event: ErrorEvent) => void) | null = null;
  onmessageerror: (() => void) | null = null;
  terminated = false;
  constructor(url: URL | string, options?: WorkerOptions) {
    this.url = String(url);
    this.options = options;
    FakeWorker.made.push(this);
  }
  postMessage(message: LayoutRequest): void {
    this.sent.push(message);
  }
  answer(frame: LayoutFrame): void {
    this.onmessage?.({ data: frame } as MessageEvent<LayoutFrame>);
  }
  terminate(): void {
    this.terminated = true;
  }
  /** The worker's file failed to load, or the layout threw in it. */
  fail(message: string): void {
    this.onerror?.({ message, preventDefault: () => undefined } as ErrorEvent);
  }
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
  FakeWorker.made = [];
  reports.length = 0;
});

describe("R-3.6.126: the layout worker", () => {
  it("is our own module file, made once, and its frames go to the layout that asked until it is done", async () => {
    vi.stubGlobal("Worker", FakeWorker);
    const { startLayout } = await import("./layoutClient");
    const first: boolean[] = [];
    const second: boolean[] = [];
    startLayout(INPUT, (_, done) => first.push(done), report);
    const run = startLayout(INPUT, (_, done) => second.push(done), report);
    expect(FakeWorker.made).toHaveLength(1);
    const worker = FakeWorker.made[0] ?? new FakeWorker("");
    expect(worker.url).toMatch(/layout\.worker\.ts/);
    expect(worker.options).toEqual({ type: "module" });
    const [a, b] = worker.sent;
    expect(a).toEqual({ kind: "layout", id: expect.any(Number) as number, input: INPUT });
    const idA = a?.id ?? -1;
    const idB = b?.id ?? -1;
    worker.answer({ id: idA, positions: new Float64Array(6), done: false });
    worker.answer({ id: idA, positions: new Float64Array(6), done: true });
    // Nothing goes to a layout that is done.
    worker.answer({ id: idA, positions: new Float64Array(6), done: false });
    expect(first).toEqual([false, true]);
    run.cancel();
    expect(worker.sent.at(-1)).toEqual({ kind: "cancel", id: idB });
    worker.answer({ id: idB, positions: new Float64Array(6), done: true });
    expect(second).toEqual([]);
    // Cancelling twice sends nothing more.
    run.cancel();
    expect(worker.sent).toHaveLength(3);
  });

  it("lays out in the page where no worker can run, and stops when cancelled", async () => {
    vi.stubGlobal("Worker", undefined);
    const { startLayout } = await import("./layoutClient");
    const frames: Float64Array[] = [];
    await new Promise<void>((resolve) => {
      startLayout(
        INPUT,
        (positions, done) => {
          frames.push(positions);
          if (done) resolve();
        },
        report,
      );
    });
    expect(frames.at(-1)).toEqual(settledLayout(INPUT));
    let after = 0;
    const run = startLayout(
      INPUT,
      () => {
        after += 1;
      },
      report,
    );
    run.cancel();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(after).toBe(0);
  });

  it("reports a worker that fails, once, and makes the waiting layouts and every later one in the page (E9)", async () => {
    vi.stubGlobal("Worker", FakeWorker);
    const { startLayout } = await import("./layoutClient");
    const done: string[] = [];
    let cancelledFrames = 0;
    startLayout(INPUT, (_, last) => last && done.push("a"), report);
    const cancelled = startLayout(
      INPUT,
      () => {
        cancelledFrames += 1;
      },
      report,
    );
    const worker = FakeWorker.made[0] ?? new FakeWorker("");
    worker.fail("Failed to fetch layout.worker.js");
    cancelled.cancel();
    expect(worker.terminated).toBe(true);
    expect(reports.map(([e, operation]) => [e.code, operation])).toEqual([["internal", "graphLayout"]]);
    expect(reports[0]?.[0].message).toContain("Failed to fetch layout.worker.js");
    // The page lays it out instead, to the end; nothing more goes to the dead worker.
    await vi.waitFor(() => {
      expect(done).toEqual(["a"]);
    });
    expect(cancelledFrames).toBeLessThanOrEqual(1);
    const sent = worker.sent.length;
    const frames: Float64Array[] = [];
    await new Promise<void>((resolve) => {
      startLayout(
        INPUT,
        (positions, last) => {
          frames.push(positions);
          if (last) resolve();
        },
        report,
      );
    });
    expect(frames.at(-1)).toEqual(settledLayout(INPUT));
    expect(worker.sent).toHaveLength(sent);
    expect(FakeWorker.made).toHaveLength(1);
    expect(reports).toHaveLength(1);
  });

  it("in the worker, lays out each graph it is asked for to the end, unless cancelled", async () => {
    const posted: LayoutFrame[] = [];
    const scope = { onmessage: null as ((event: MessageEvent<LayoutRequest>) => void) | null, postMessage: (m: LayoutFrame) => posted.push(m) };
    vi.stubGlobal("self", scope);
    await import("./layout.worker");
    const send = (request: LayoutRequest) => scope.onmessage?.({ data: request } as MessageEvent<LayoutRequest>);
    send({ kind: "layout", id: 1, input: INPUT });
    send({ kind: "layout", id: 2, input: { ...INPUT, seed: 9 } });
    send({ kind: "layout", id: 3, input: INPUT });
    send({ kind: "cancel", id: 3 });
    await vi.waitFor(() => {
      expect(posted.filter((f) => f.done).map((f) => f.id).sort()).toEqual([1, 2]);
    });
    expect(posted.filter((f) => f.id === 1).at(-1)?.positions).toEqual(settledLayout(INPUT));
    // Layout 3 sent its first frame before the cancel was read, and nothing after it.
    expect(posted.filter((f) => f.id === 3).length).toBeLessThanOrEqual(1);
  });
});
