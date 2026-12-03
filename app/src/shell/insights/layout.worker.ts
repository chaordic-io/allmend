// SPDX-License-Identifier: AGPL-3.0-or-later
// The graphs' layout worker (decision 2026-12-01-graphs-are-drawn-with-d3-force-…): our own file,
// loaded by URL (`'self'` in the content security policy; a Blob-URL worker would be refused).
// Each graph is laid out a frame every few ticks, yielding between frames so another graph's
// frames (two panes, two graphs) and a cancel are taken in turn.
import { streamFrames, type LayoutFrame, type LayoutRequest } from "./layout";

interface Scope {
  onmessage: ((event: MessageEvent<LayoutRequest>) => void) | null;
  postMessage(message: LayoutFrame, transfer: Transferable[]): void;
}

const scope = self as unknown as Scope;
const live = new Set<number>();

scope.onmessage = (event) => {
  const request = event.data;
  if (request.kind === "cancel") {
    live.delete(request.id);
    return;
  }
  const id = request.id;
  live.add(id);
  streamFrames(
    request.input,
    (positions, done) => {
      if (done) live.delete(id);
      scope.postMessage({ id, positions, done }, [positions.buffer]);
    },
    (step) => setTimeout(step, 0),
    () => live.has(id),
  );
};
