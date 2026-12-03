// SPDX-License-Identifier: AGPL-3.0-or-later
// The graphs' force layout (R-3.6.125, R-3.6.126; decision 2026-12-01-graphs-are-drawn-with-d3-force-…):
// d3-force, run off the UI thread in our own worker (layout.worker.ts), positions streamed to the
// page a few ticks at a time. Pure and seeded, so the same graph and seed always lay out the same
// way (a property test pins it), and the worker and the in-page fallback give the same answer.
import { forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY, type SimulationNodeDatum } from "d3-force";

/** A graph to lay out: nodes by position, edges between them, each node's radius. */
export interface LayoutInput {
  /** Each node's drawn radius, which keeps nodes apart (the collision force). */
  readonly radii: readonly number[];
  /** Edges by node position. */
  readonly edges: readonly (readonly [number, number])[];
  /** The node pinned at the origin (the local graph's centre), or null. */
  readonly pinned: number | null;
  /** The random source's seed: the same seed lays the same graph out the same way. */
  readonly seed: number;
  /**
   * Where nodes start (`x, y` per node; NaN for a node to place anew), or null to start afresh:
   * a graph that changed a little settles from where it was drawn, so its nodes don't jump.
   */
  readonly start?: Float64Array | null;
}

/** How hot a layout starts that keeps most of its positions (afresh: 1). */
export const WARM_ALPHA = 0.3;

/** Ticks between two frames sent to the page. */
export const TICKS_PER_FRAME = 10;
/** The layout settles when the simulation's heat falls below this (d3's default is 0.001; the spike stopped at 0.05 too). */
export const SETTLED_ALPHA = 0.05;
/** How fast it cools per tick (d3's default is about 0.0228): settled in about 100 ticks. */
export const ALPHA_DECAY = 0.03;
/** At most this many ticks, whatever the heat. */
export const MAX_TICKS = 400;

/** mulberry32: a small, seedable random source (d3-force asks for one, `randomSource`). */
export function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

interface Body extends SimulationNodeDatum {
  readonly r: number;
}

/**
 * The layout, frame by frame: each yielded array holds every node's `x, y` in turn (the first
 * frame is the starting arrangement, before any tick); the last frame is the settled one.
 */
export function* layoutFrames(input: LayoutInput): Generator<Float64Array, void, undefined> {
  const start = input.start ?? null;
  const bodies: Body[] = input.radii.map((r, i) => {
    if (i === input.pinned) return { r, fx: 0, fy: 0 };
    const x = start?.[i * 2] ?? NaN;
    const y = start?.[i * 2 + 1] ?? NaN;
    return Number.isFinite(x) && Number.isFinite(y) ? { r, x, y } : { r };
  });
  const warm = start !== null && bodies.some((b, i) => i !== input.pinned && b.x !== undefined);
  const count = bodies.length;
  const links = input.edges.filter(([a, b]) => a !== b && a < count && b < count).map(([source, target]) => ({ source, target }));
  const simulation = forceSimulation<Body>(bodies)
    .randomSource(seeded(input.seed))
    .force(
      "link",
      forceLink<Body, { source: number | Body; target: number | Body }>(links).distance((l) => 24 + (l.source as Body).r + (l.target as Body).r),
    )
    .force("charge", forceManyBody<Body>().strength(-90).distanceMax(600))
    .force("collide", forceCollide<Body>((b) => b.r + 3))
    // A gentle pull to the middle keeps parts that link to nothing on the page.
    .force("x", forceX<Body>(0).strength(0.04))
    .force("y", forceY<Body>(0).strength(0.04))
    .alpha(warm ? WARM_ALPHA : 1)
    .alphaDecay(ALPHA_DECAY)
    .stop();
  const frame = (): Float64Array => {
    const out = new Float64Array(count * 2);
    bodies.forEach((b, i) => {
      out[i * 2] = b.x ?? 0;
      out[i * 2 + 1] = b.y ?? 0;
    });
    return out;
  };
  yield frame();
  if (count === 0) return;
  for (let ticks = 0; ticks < MAX_TICKS && simulation.alpha() >= SETTLED_ALPHA; ticks += TICKS_PER_FRAME) {
    simulation.tick(TICKS_PER_FRAME);
    yield frame();
  }
}

/** The settled layout at once (tests, and the fallback where no worker can run). */
export function settledLayout(input: LayoutInput): Float64Array {
  let last: Float64Array = new Float64Array(0);
  for (const frame of layoutFrames(input)) last = frame;
  return last;
}

/** A message to the worker: lay out `input`, answering with `id`; or stop the layout `id`. */
export type LayoutRequest = { readonly kind: "layout"; readonly id: number; readonly input: LayoutInput } | { readonly kind: "cancel"; readonly id: number };

/** A message from the worker: a frame of layout `id`, and whether it is the last. */
export interface LayoutFrame {
  readonly id: number;
  readonly positions: Float64Array;
  readonly done: boolean;
}

/** A seed from a graph's own identity (its centre or filter), so reopening it lays it out as before. */
export function seedOf(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i += 1) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

/**
 * Streams `input`'s frames to `post`, one per `schedule`d step, the last with `done`, while
 * `current()` holds; the worker and the in-page fallback both run the layout so.
 */
export function streamFrames(input: LayoutInput, post: (positions: Float64Array, done: boolean) => void, schedule: (step: () => void) => void, current: () => boolean): void {
  const frames = layoutFrames(input);
  let pending: Float64Array | null = null;
  const step = () => {
    if (!current()) return;
    const next = frames.next();
    if (pending !== null) post(pending, next.done === true);
    if (next.done === true) return;
    pending = next.value;
    schedule(step);
  };
  step();
}
