// SPDX-License-Identifier: AGPL-3.0-or-later
// The resize handles in the real app (R-3.6.107, R-3.6.150, R-3.6.151;
// docs/decisions/2026-12-03-resize-handles-move-once-per-frame-and-size-work-waits-for-t.md): the
// split view's divider dragged across a long note shown in both panes, its local graph open,
// with the frames timed against the budget the spec states; and the sidebar's and the side
// panel's edges dragged, by the keyboard too, their widths kept across a reload.
import { MOD, openNote, shot } from "./app";
import { expect, test } from "./fixtures";

const TITLE = "Long read";

/** The side panel's drawn width, the note's text's, the handle's value and most, and the note's room limit. */
interface Room {
  readonly side: number;
  readonly main: number;
  readonly now: number;
  readonly max: number;
  readonly limit: number;
}

/** A long note: 1,600 lines of headings, paragraphs, lists and links (the local graph has neighbours). */
function longNote(): string {
  const lines = [`# ${TITLE}`, ""];
  for (let section = 1; lines.length < 1_600; section++) {
    lines.push(`## Part ${String(section)}`, "");
    for (let p = 0; p < 4; p++) {
      lines.push(
        `Paragraph ${String(p + 1)} of part ${String(section)} runs long enough to wrap at the width of a pane, and it wraps again as the divider moves: see [[Landing page]] and [[Meeting notes]] for the background, **bold words**, _a few in italics_ and \`some code\`.`,
        "",
      );
    }
    lines.push("- A first point to remember", "- A second point, with a [[Landing page]] link", "  - Nested below it", "1. One", "2. Two", "");
  }
  return lines.join("\n");
}

/** The budget of R-3.6.107: no frame longer than this while the divider is dragged… */
const MAX_FRAME_MS = 50;
/** …and half of them no longer than this. */
const MEDIAN_FRAME_MS = 20;

/** Scrolls every pane's local graph section into view, where it is drawn (R-3.6.125). */
const SHOW_GRAPHS = "for (const g of document.querySelectorAll('.local-graph')) g.scrollIntoView({ block: 'nearest' }); return true;";
/** Scrolls everything back to its top (the graphs stay drawn), so the drag starts where it did. */
const SCROLL_BACK = "window.scrollTo(0, 0); for (const e of document.querySelectorAll('*')) if (e.scrollTop > 0) e.scrollTop = 0; return true;";

/** Starts timing every animation frame of the page. */
const START_FRAMES = `
  window.__frames = [];
  window.__timing = true;
  let last = null;
  const tick = (now) => {
    if (last !== null) window.__frames.push(now - last);
    last = now;
    if (window.__timing) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  return true;
`;
/** Stops timing; the frames' durations in milliseconds. */
const STOP_FRAMES = "window.__timing = false; return window.__frames;";

/** The centre of the first element `selector` names, and its parent's box. */
const centreOf = (selector: string) => `
  const el = document.querySelector(${JSON.stringify(selector)});
  const r = el.getBoundingClientRect();
  const p = el.parentElement.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + Math.min(r.height / 2, 300), left: p.left, width: p.width };
`;

function stats(frames: readonly number[]) {
  const sorted = [...frames].sort((a, b) => a - b);
  const at = (q: number) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? 0;
  const round = (n: number) => Math.round(n * 10) / 10;
  return { frames: sorted.length, median: round(at(0.5)), p95: round(at(0.95)), max: round(sorted.at(-1) ?? 0), over50: sorted.filter((f) => f > MAX_FRAME_MS).length };
}

/** Points from `from` to `to`, `steps` of them, as a hand moves. */
function path(from: { x: number; y: number }, to: { x: number; y: number }, steps: number) {
  return Array.from({ length: steps + 1 }, (_, i) => ({ x: from.x + ((to.x - from.x) * i) / steps, y: from.y + ((to.y - from.y) * i) / steps }));
}

test("R-3.6.107: the divider follows a drag across a long note and its local graph within the frame budget", async ({ launch }, testInfo) => {
  const { app } = await launch({ files: { [`${TITLE}.md`]: longNote() } });
  // Room for two panes: 1,100 px beside the sidebar.
  await app.resize(1440, 900);
  await openNote(app, TITLE);
  // The local graph is drawn once its section is on screen (R-3.6.125, R-3.6.154): scrolled to,
  // as a person scrolls down to it.
  await app.evaluate(SHOW_GRAPHS);
  await app.waitFor({ role: "group", name: `Links of ${TITLE}` }, 15_000);
  // The same note beside: the long note and its local graph in both panes.
  await app.press(`${MOD}+\\`);
  const right = { role: "region", name: "Right pane" } as const;
  await app.waitFor({ role: "textbox", name: `Text of ${TITLE}`, within: right }, 15_000);
  await app.evaluate(SHOW_GRAPHS);
  await app.waitFor({ role: "group", name: `Links of ${TITLE}`, within: right }, 15_000);
  await app.evaluate(SCROLL_BACK);
  const divider = { role: "separator", name: "Resize panes" } as const;
  await app.waitFor(divider);
  const start = await app.evaluate<{ x: number; y: number; left: number; width: number }>(centreOf(".pane-divider"));
  // Left by 30 % of the workspace, then right by 50 %, then back to 40 %: 270 moves 2 ms apart,
  // more than a frame brings (a fast mouse or a trackpad reports at up to 500 Hz).
  const left = { x: start.x - start.width * 0.3, y: start.y };
  const rightmost = { x: start.x + start.width * 0.2, y: start.y };
  const end = { x: start.left + start.width * 0.4, y: start.y };
  const points = [...path(start, left, 90), ...path(left, rightmost, 120).slice(1), ...path(rightmost, end, 60).slice(1)];
  await app.evaluate(START_FRAMES);
  await app.drag(points, 2);
  const frames = await app.evaluate<number[]>(STOP_FRAMES);
  const measured = stats(frames);
  await testInfo.attach("divider frame times (ms)", { body: JSON.stringify({ ...measured, all: frames.map((f) => Math.round(f * 10) / 10) }, null, 1), contentType: "application/json" });
  // Said in the run's output too, for the numbers in the spec (R-3.6.107).
  process.stdout.write(`[${testInfo.project.name}] divider drag frames: ${JSON.stringify(measured)}\n`);
  // Where it was let go: 40 %, kept on the device (R-3.6.108).
  await expect.poll(() => app.evaluate<string | null>("return document.querySelector('.pane-divider').getAttribute('aria-valuenow');")).toBe("40");
  await expect
    .poll(() => app.evaluate<number | null>("const l = JSON.parse(localStorage.getItem('layout') || 'null'); return l && Math.round(l.divider * 100);"))
    .toBe(40);
  expect(await app.evaluate<boolean>("return document.documentElement.hasAttribute('data-resizing');")).toBe(false);
  await shot(app, testInfo, "after the drag");
  expect(measured.frames).toBeGreaterThan(10);
  expect(measured.max).toBeLessThanOrEqual(MAX_FRAME_MS);
  expect(measured.median).toBeLessThanOrEqual(MEDIAN_FRAME_MS);
});

test("R-3.6.150, R-3.6.151: the sidebar's and the side panel's edges are dragged and keyed, and kept", async ({ launch }, testInfo) => {
  const { app } = await launch();
  await app.resize(1440, 900);
  await openNote(app, "Landing page");
  const sidebarEdge = { role: "separator", name: "Resize sidebar" } as const;
  const sideEdge = { role: "separator", name: "Resize side panel" } as const;
  await app.waitFor(sidebarEdge);
  await app.waitFor(sideEdge);
  const sidebarWidth = "return Math.round(document.getElementById('sidebar').getBoundingClientRect().width);";
  const sideWidth = "return Math.round(document.querySelector('.note__side').getBoundingClientRect().width);";
  expect(await app.evaluate<number>(sidebarWidth)).toBe(260);
  expect(await app.evaluate<number>(sideWidth)).toBe(260);
  // The sidebar's edge, dragged 100 px right.
  const edge = await app.evaluate<{ x: number; y: number }>(centreOf(".sidebar-handle"));
  await app.drag(path(edge, { x: edge.x + 100, y: edge.y }, 10), 16);
  await expect.poll(() => app.evaluate<number>(sidebarWidth)).toBe(360);
  // The side panel's edge, dragged 80 px left: the panel is wider.
  const side = await app.evaluate<{ x: number; y: number }>(centreOf(".note__resize"));
  await app.drag(path(side, { x: side.x - 80, y: side.y }, 10), 16);
  await expect.poll(() => app.evaluate<number>(sideWidth)).toBe(340);
  await shot(app, testInfo, "wider sidebar and side panel");
  // Kept on the device: the same after a reload.
  await app.reload();
  await app.waitFor({ role: "textbox", name: "Text of Landing page" }, 15_000);
  await expect.poll(() => app.evaluate<number>(sidebarWidth)).toBe(360);
  await expect.poll(() => app.evaluate<number>(sideWidth)).toBe(340);
  // By the keyboard: Home is the narrowest.
  await app.evaluate<boolean>("document.querySelector('.sidebar-handle').focus(); return true;");
  await app.press("Home");
  await expect.poll(() => app.evaluate<number>(sidebarWidth)).toBe(200);
  await app.press("ArrowRight");
  await expect.poll(() => app.evaluate<number>(sidebarWidth)).toBe(216);
  // The side panel's room limit, drawn by the stylesheet (`100% - 392px` in `.note`) and said by
  // the handle (panelWidths.ts panelBounds), agree in a real browser: the sidebar at its most and a
  // narrower window leave the note too little for the kept 340 px, so the panel is drawn narrower,
  // at the handle's value and most, and the note's text keeps 360 px.
  await app.press("End");
  await expect.poll(() => app.evaluate<number>(sidebarWidth)).toBe(480);
  await app.resize(1200, 900);
  await expect.poll(() => app.evaluate<number>(sidebarWidth)).toBe(480);
  const room = `
    const note = document.querySelector('.note');
    const handle = document.querySelector('.note__resize');
    return {
      side: document.querySelector('.note__side').getBoundingClientRect().width,
      main: document.querySelector('.note__main').getBoundingClientRect().width,
      now: Number(handle.getAttribute('aria-valuenow')),
      max: Number(handle.getAttribute('aria-valuemax')),
      limit: Math.floor(note.getBoundingClientRect().width - 392),
    };
  `;
  // The room binds: below the window's share (35 % of 1,200 px) and the kept 340 px.
  await expect.poll(async () => (await app.evaluate<Room>(room)).limit).toBeLessThan(340);
  // …yet above the panel's least, where the room is what limits it.
  expect((await app.evaluate<Room>(room)).limit).toBeGreaterThan(200);
  await app.evaluate<boolean>("document.querySelector('.note__resize').focus(); return true;");
  await app.press("End");
  await expect
    .poll(async () => {
      const r = await app.evaluate<Room>(room);
      return { drawnAsSaid: Math.abs(r.side - r.now) < 1, valueIsMost: r.now === r.max, mostIsRoom: r.max === Math.max(200, r.limit) };
    })
    .toEqual({ drawnAsSaid: true, valueIsMost: true, mostIsRoom: true });
  expect((await app.evaluate<Room>(room)).main).toBeGreaterThanOrEqual(360);
  await shot(app, testInfo, "side panel at the note's room limit");
});
