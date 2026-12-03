// SPDX-License-Identifier: AGPL-3.0-or-later
// Runs a graph's layout off the UI thread (R-3.6.125; decision 2026-12-01-graphs-are-drawn-with-d3-force-…):
// in the layout worker, one for the page, and frames come back as they are made. Where no worker
// can run (the test DOM), or the worker failed (its file didn't load, or the layout threw in it),
// the same frames are made in the page, one per task.
import { CoreError } from "../../core/errors";
import { streamFrames, type LayoutFrame, type LayoutInput, type LayoutRequest } from "./layout";

/** A layout under way. */
export interface LayoutRun {
  cancel(): void;
}

type Listener = (positions: Float64Array, done: boolean) => void;

/** Reports a failure to the platform's client-error port (E9). */
export type LayoutReport = (error: CoreError, operation: string) => void;

/** A layout the worker is making: its input (to make it in the page if the worker fails), its listener and who to report to. */
interface Waiting {
  readonly input: LayoutInput;
  readonly onFrame: Listener;
  readonly report: LayoutReport;
  /** Where the page took the layout over, its own cancel. */
  takenOver: LayoutRun | null;
}

let worker: Worker | null = null;
/** Whether the worker failed: every later layout is made in the page. */
let failed = false;
const waiting = new Map<number, Waiting>();
let nextId = 1;

/** Makes the layout in the page, a frame per task, until cancelled. */
function inPage(input: LayoutInput, onFrame: Listener): LayoutRun {
  let live = true;
  streamFrames(input, onFrame, (step) => setTimeout(step, 0), () => live);
  return {
    cancel: () => {
      live = false;
    },
  };
}

/** The worker failed: reported once (by the layouts waiting on it), and the page makes their layouts instead. */
function workerFailed(detail: string): void {
  worker?.terminate();
  worker = null;
  failed = true;
  const error = new CoreError("internal", `graph layout worker: ${detail}`);
  const reporters = new Set<LayoutReport>();
  for (const w of waiting.values()) {
    reporters.add(w.report);
    w.takenOver = inPage(w.input, w.onFrame);
  }
  waiting.clear();
  for (const report of reporters) report(error, "graphLayout");
}

function theWorker(): Worker | null {
  if (failed || typeof Worker === "undefined") return null;
  if (worker === null) {
    worker = new Worker(new URL("./layout.worker.ts", import.meta.url), { type: "module" });
    worker.onmessage = (event: MessageEvent<LayoutFrame>) => {
      const { id, positions, done } = event.data;
      waiting.get(id)?.onFrame(positions, done);
      if (done) waiting.delete(id);
    };
    worker.onerror = (event: ErrorEvent) => {
      event.preventDefault();
      workerFailed(event.message || "failed");
    };
    worker.onmessageerror = () => {
      workerFailed("a frame could not be read");
    };
  }
  return worker;
}

/**
 * Lays `input` out, calling `onFrame` with each frame (the last with `done`) until cancelled. A
 * worker failure goes to `report` and the layout goes on in the page.
 */
export function startLayout(input: LayoutInput, onFrame: Listener, report: LayoutReport): LayoutRun {
  const id = nextId;
  nextId += 1;
  const host = theWorker();
  if (host === null) return inPage(input, onFrame);
  const entry: Waiting = { input, onFrame, report, takenOver: null };
  waiting.set(id, entry);
  host.postMessage({ kind: "layout", id, input } satisfies LayoutRequest);
  return {
    cancel: () => {
      entry.takenOver?.cancel();
      entry.takenOver = null;
      if (!waiting.delete(id)) return;
      host.postMessage({ kind: "cancel", id } satisfies LayoutRequest);
    },
  };
}
