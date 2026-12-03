// SPDX-License-Identifier: AGPL-3.0-or-later
// The global graph's drawing (R-3.6.127; decision 2026-12-01-graphs-are-drawn-with-d3-force-…):
// a Canvas2D, the layout in the worker, frames drawn as they come. Point at a node to light its
// neighbours, click to open a note or expand a folder's cluster, drag to pan, wheel or the
// buttons to zoom. With the focus on the drawing, the arrows move between nodes and Enter opens,
// each node announced as it is reached; the list beside it is the drawing's text alternative.
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import type { Subgraph } from "../../core/types";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import { useTheme } from "../../theme/ThemeProvider";
import { byProminence, labelOf, layoutInput, neighboursOf, nodeKey, radiusOf, startFrom, useStableGraph } from "./graphModel";
import { seedOf } from "./layout";
import { startLayout } from "./layoutClient";
import { cancelWhenResized, whenResized } from "../layout/resizing";
import { arrowDirection, nextNode } from "./spatial";

/** The drawing's height in CSS pixels. */
export const CANVAS_HEIGHT = 480;
/** The most labels drawn at once, the most linked first (the active node's neighbourhood always). */
export const MAX_LABELS = 30;
const MIN_SCALE = 0.05;
const MAX_SCALE = 8;

interface View {
  scale: number;
  x: number;
  y: number;
  /** Whether the view follows the layout (until the person pans or zooms). */
  fit: boolean;
}

/** The node at a point of the drawing (layout units), the nearest within its radius and a little; null for none. */
export function nodeAt(graph: Subgraph, positions: Float64Array, x: number, y: number, slack: number): number | null {
  let best: number | null = null;
  let bestDistance = Infinity;
  graph.nodes.forEach((node, i) => {
    const dx = (positions[i * 2] ?? 0) - x;
    const dy = (positions[i * 2 + 1] ?? 0) - y;
    const distance = Math.hypot(dx, dy);
    if (distance <= radiusOf(node, false) + slack && distance < bestDistance) {
      best = i;
      bestDistance = distance;
    }
  });
  return best;
}

function colours(element: Element) {
  const style = getComputedStyle(element);
  const read = (name: string, fallback: string) => style.getPropertyValue(name).trim() || fallback;
  return {
    edge: read("--graph-edge", "#c9c4bb"),
    note: read("--graph-note", "#2f5fd0"),
    cluster: read("--graph-cluster", "#7a5cc2"),
    task: read("--graph-task", "#8a857c"),
    lit: read("--graph-lit", "#d97706"),
    text: read("--text", "#1f1d1a"),
    halo: read("--surface", "#ffffff"),
  };
}

export function GraphCanvas({
  graph: answer,
  seed,
  label,
  nameOf,
  onOpen,
}: {
  readonly graph: Subgraph;
  /** The layout's seed text (the filter): the same graph lays out the same way. */
  readonly seed: string;
  /** The drawing's accessible name: what it shows, in words. */
  readonly label: string;
  /** A node's accessible name, announced when the arrows reach it. */
  readonly nameOf: (index: number) => string;
  /** Opens a note, or expands a cluster. */
  readonly onOpen: (index: number) => void;
}) {
  const t = useT();
  const { theme } = useTheme();
  const graph = useStableGraph(answer);
  const canvas = useRef<HTMLCanvasElement>(null);
  const positions = useRef<Float64Array>(new Float64Array(graph.nodes.length * 2));
  const drawn = useRef(new Map<string, readonly [number, number]>());
  const view = useRef<View>({ scale: 1, x: 0, y: 0, fit: true });
  const active = useRef<number | null>(null);
  // The keyboard's node, by its key, so a new answer (a revision) never moves it to another node.
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const focus = useMemo(() => {
    if (focusKey === null) return null;
    const at = graph.nodes.findIndex((node) => nodeKey(node) === focusKey);
    return at < 0 ? null : at;
  }, [graph, focusKey]);
  const setFocus = useCallback(
    (index: number | null) => {
      const node = index === null ? undefined : graph.nodes[index];
      setFocusKey(node === undefined ? null : nodeKey(node));
    },
    [graph],
  );
  const [width, setWidth] = useState(800);
  const frame = useRef<number | null>(null);
  const neighbours = useMemo(() => neighboursOf(graph), [graph]);
  // The labels drawn whatever is pointed at: clusters, then the most linked notes (the list's order).
  const labelled = useMemo(() => new Set(byProminence(graph).slice(0, MAX_LABELS)), [graph]);

  const draw = useCallback(() => {
    frame.current = null;
    const element = canvas.current;
    const context = element?.getContext("2d") ?? null;
    if (element === null || context === null) return;
    const ratio = window.devicePixelRatio || 1;
    const at = positions.current;
    const v = view.current;
    if (v.fit && graph.nodes.length > 0) {
      let minX = Infinity;
      let minY = Infinity;
      let maxX = -Infinity;
      let maxY = -Infinity;
      graph.nodes.forEach((node, i) => {
        const r = radiusOf(node, false);
        minX = Math.min(minX, (at[i * 2] ?? 0) - r);
        maxX = Math.max(maxX, (at[i * 2] ?? 0) + r);
        minY = Math.min(minY, (at[i * 2 + 1] ?? 0) - r);
        maxY = Math.max(maxY, (at[i * 2 + 1] ?? 0) + r);
      });
      const scale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, Math.min((width - 40) / Math.max(maxX - minX, 1), (CANVAS_HEIGHT - 40) / Math.max(maxY - minY, 1))));
      v.scale = Math.min(scale, 2);
      v.x = width / 2 - ((minX + maxX) / 2) * v.scale;
      v.y = CANVAS_HEIGHT / 2 - ((minY + maxY) / 2) * v.scale;
    }
    const c = colours(element);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, width, CANVAS_HEIGHT);
    context.setTransform(ratio * v.scale, 0, 0, ratio * v.scale, ratio * v.x, ratio * v.y);
    const lit = active.current === null ? null : (neighbours[active.current] ?? null);
    context.lineWidth = 1 / v.scale;
    for (const e of graph.edges) {
      const on = active.current !== null && (e.from === active.current || e.to === active.current);
      context.strokeStyle = on ? c.lit : c.edge;
      context.globalAlpha = lit !== null && !on ? 0.25 : 1;
      context.lineWidth = (on ? 2 : Math.min(3, 0.5 + Math.log2(e.count + 1) / 2)) / v.scale;
      context.beginPath();
      context.moveTo(at[e.from * 2] ?? 0, at[e.from * 2 + 1] ?? 0);
      context.lineTo(at[e.to * 2] ?? 0, at[e.to * 2 + 1] ?? 0);
      context.stroke();
    }
    graph.nodes.forEach((node, i) => {
      const on = i === active.current || i === focus;
      context.globalAlpha = lit !== null && !on && !lit.has(i) ? 0.3 : 1;
      context.fillStyle = on ? c.lit : node.kind === "cluster" ? c.cluster : node.kind === "task" ? c.task : c.note;
      context.beginPath();
      context.arc(at[i * 2] ?? 0, at[i * 2 + 1] ?? 0, radiusOf(node, false), 0, Math.PI * 2);
      context.fill();
      if (i === focus) {
        // The keyboard's place: a ring, so it never relies on colour alone (WCAG 1.4.1).
        context.strokeStyle = c.text;
        context.lineWidth = 2 / v.scale;
        context.stroke();
      }
    });
    context.globalAlpha = 1;
    context.font = `${String(12 / v.scale)}px system-ui, sans-serif`;
    context.textAlign = "center";
    context.lineWidth = 3 / v.scale;
    context.strokeStyle = c.halo;
    context.fillStyle = c.text;
    graph.nodes.forEach((node, i) => {
      const near = i === active.current || i === focus || (lit?.has(i) ?? false);
      if (!near && !labelled.has(i) && v.scale < 1.5) return;
      const x = at[i * 2] ?? 0;
      const y = (at[i * 2 + 1] ?? 0) - radiusOf(node, false) - 4 / v.scale;
      const text = labelOf(node);
      context.strokeText(text, x, y);
      context.fillText(text, x, y);
    });
  }, [graph, neighbours, labelled, width, focus]);

  const schedule = useCallback(() => {
    frame.current ??= requestAnimationFrame(draw);
  }, [draw]);
  // The layout's frames draw through the latest `schedule`, so a focus move or a resize never
  // lays the graph out again (nor resets the zoom and pan).
  const scheduleRef = useRef(schedule);
  const platform = usePlatform();
  useEffect(() => {
    scheduleRef.current = schedule;
  }, [schedule]);

  // Draw again when what is drawn, the theme or the size changes.
  useEffect(() => {
    schedule();
  }, [schedule, theme]);

  useEffect(
    () => () => {
      if (frame.current !== null) cancelAnimationFrame(frame.current);
    },
    [],
  );

  useEffect(() => {
    const element = canvas.current?.parentElement;
    if (element === null || element === undefined || typeof ResizeObserver === "undefined") return;
    // While a resize handle is dragged the drawing keeps its size and is drawn again once, at the
    // width the drag ends at (R-3.6.107): observing afresh reports the size then.
    const again = () => {
      observer.unobserve(element);
      observer.observe(element);
    };
    const observer = new ResizeObserver((entries) => {
      if (whenResized(again)) return;
      const w = entries[0]?.contentRect.width ?? 0;
      if (w > 0) setWidth(Math.round(w));
    });
    observer.observe(element);
    return () => {
      cancelWhenResized(again);
      observer.disconnect();
    };
  }, []);

  useEffect(() => {
    const keys = graph.nodes.map(nodeKey);
    view.current.fit = true;
    const run = startLayout(
      { ...layoutInput(graph, false, seedOf(seed)), start: startFrom(keys, drawn.current) },
      (next) => {
        positions.current = next;
        keys.forEach((key, i) => drawn.current.set(key, [next[i * 2] ?? 0, next[i * 2 + 1] ?? 0]));
        scheduleRef.current();
      },
      (error, operation) => {
        platform.reportError(error, operation);
      },
    );
    return () => {
      run.cancel();
    };
  }, [graph, seed, platform]);

  /** Zooms by `factor` around a point of the drawing (CSS pixels); the view stops following the layout. */
  const zoom = useCallback(
    (factor: number, cx: number, cy: number) => {
      const v = view.current;
      const scale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, v.scale * factor));
      v.x = cx - ((cx - v.x) * scale) / v.scale;
      v.y = cy - ((cy - v.y) * scale) / v.scale;
      v.scale = scale;
      v.fit = false;
      schedule();
    },
    [schedule],
  );

  // The wheel zooms around the pointer; the listener is not passive, so the page doesn't scroll.
  useEffect(() => {
    const element = canvas.current;
    if (element === null) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const rect = element.getBoundingClientRect();
      zoom(event.deltaY < 0 ? 1.2 : 1 / 1.2, event.clientX - rect.left, event.clientY - rect.top);
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      element.removeEventListener("wheel", onWheel);
    };
  }, [zoom]);

  const toWorld = (event: PointerEvent): [number, number] => {
    const rect = event.currentTarget.getBoundingClientRect();
    const v = view.current;
    return [(event.clientX - rect.left - v.x) / v.scale, (event.clientY - rect.top - v.y) / v.scale];
  };

  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const onPointerDown = (event: PointerEvent<HTMLCanvasElement>) => {
    drag.current = { x: event.clientX, y: event.clientY, moved: false };
  };
  const onPointerMove = (event: PointerEvent<HTMLCanvasElement>) => {
    const d = drag.current;
    if (d !== null && (d.moved || Math.hypot(event.clientX - d.x, event.clientY - d.y) > 3)) {
      const v = view.current;
      v.x += event.clientX - d.x;
      v.y += event.clientY - d.y;
      v.fit = false;
      drag.current = { x: event.clientX, y: event.clientY, moved: true };
      schedule();
      return;
    }
    const [x, y] = toWorld(event);
    const hit = nodeAt(graph, positions.current, x, y, 3 / view.current.scale);
    if (hit !== active.current) {
      active.current = hit;
      event.currentTarget.classList.toggle("graph-canvas--pointing", hit !== null);
      schedule();
    }
  };
  const onPointerUp = (event: PointerEvent<HTMLCanvasElement>) => {
    const d = drag.current;
    drag.current = null;
    if (d === null || d.moved) return;
    const [x, y] = toWorld(event);
    const hit = nodeAt(graph, positions.current, x, y, 3 / view.current.scale);
    if (hit !== null) onOpen(hit);
  };
  const onPointerLeave = (event: PointerEvent<HTMLCanvasElement>) => {
    drag.current = null;
    event.currentTarget.classList.remove("graph-canvas--pointing");
    if (active.current === null) return;
    active.current = null;
    schedule();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLCanvasElement>) => {
    const count = graph.nodes.length;
    if (count === 0) return;
    const direction = arrowDirection(event.key);
    let next: number | null;
    if (direction !== null) next = focus === null ? 0 : nextNode(positions.current, focus, direction);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = count - 1;
    else if (event.key === "Enter" && focus !== null) {
      event.preventDefault();
      onOpen(focus);
      return;
    } else if (event.key === "+" || event.key === "=") {
      event.preventDefault();
      zoom(1.25, width / 2, CANVAS_HEIGHT / 2);
      return;
    } else if (event.key === "-") {
      event.preventDefault();
      zoom(1 / 1.25, width / 2, CANVAS_HEIGHT / 2);
      return;
    } else return;
    event.preventDefault();
    if (next !== null) setFocus(next);
  };

  return (
    <div className="graph-canvas">
      <div className="graph-canvas__tools" role="group" aria-label={t("graph.zoom")}>
        <button
          type="button"
          className="button button--small"
          onClick={() => {
            zoom(1.25, width / 2, CANVAS_HEIGHT / 2);
          }}
        >
          {t("graph.zoomIn")}
        </button>
        <button
          type="button"
          className="button button--small"
          onClick={() => {
            zoom(1 / 1.25, width / 2, CANVAS_HEIGHT / 2);
          }}
        >
          {t("graph.zoomOut")}
        </button>
        <button
          type="button"
          className="button button--small"
          onClick={() => {
            view.current.fit = true;
            schedule();
          }}
        >
          {t("graph.fit")}
        </button>
      </div>
      <canvas
        ref={canvas}
        className="graph-canvas__drawing"
        width={Math.round(width * (typeof window === "undefined" ? 1 : window.devicePixelRatio || 1))}
        height={Math.round(CANVAS_HEIGHT * (typeof window === "undefined" ? 1 : window.devicePixelRatio || 1))}
        tabIndex={0}
        role="img"
        aria-label={label}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerLeave={onPointerLeave}
        onKeyDown={onKeyDown}
        onBlur={() => {
          setFocus(null);
        }}
      />
      {/* What the arrows reached, read out as they move. */}
      <p className="visually-hidden" aria-live="polite">
        {focus === null ? "" : nameOf(focus)}
      </p>
    </div>
  );
}
