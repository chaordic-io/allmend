// SPDX-License-Identifier: AGPL-3.0-or-later
// The rendering performance pass's timing harness (step 12k): every place and interactive
// component of the app timed from the input to the frame after the page settled, in the release
// builds (desktop through tauri-driver, the web build in Chromium and WebKit), on a large vault
// (app/scripts/perfVault.ts: ~2,000 notes, ~5,600 tasks, 2,000-line notes).
//
// The budgets of R-3.6.154 (BUDGETS below): a case over its budget, or one that failed, fails its
// test at the end, after every case was measured (PERF_ASSERT=0: report only). `make perf` runs it
// (a slow suite, not part of the e2e suites' default run: it runs when PERF=1).
//   Desktop: PERF=1 E2E_APP=target/release/allmend-app TAURI_DRIVER=… xvfb-run … playwright test perf --project=desktop
//   Web:     PERF=1 E2E_WEB=1 playwright test perf --project=web-chromium --project=web-webkit
// PERF_REPS (default 15) sets the repetitions, PERF_VAULT an existing vault folder (else one is
// generated), PERF_ONLY a regular expression over the case names.
// Results: test-results/perf/<project>.jsonl (one line per case) and a summary in the output.
import { execFileSync } from "node:child_process";
import { appendFileSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DEFAULT_OPTIONS, writePerfVault } from "../../../scripts/perfVault";
import { formatHash } from "../../routing/routes";
import { MOD, runCommand, type AppDriver } from "./app";
import type { Page } from "@playwright/test";
import { expect, test, type LaunchOptions } from "./fixtures";
import { PROBE_SOURCE, REACT_HOOK_SOURCE } from "./perfProbe";

test.skip(process.env["PERF"] !== "1", "the performance harness runs with PERF=1");
// A large vault takes a while to open; each test measures many cases.
test.setTimeout(30 * 60_000);

const REPS = Number(process.env["PERF_REPS"] ?? "15");
const ONLY = process.env["PERF_ONLY"] === undefined ? null : new RegExp(process.env["PERF_ONLY"]);
const RESULTS = join(import.meta.dirname, "..", "..", "..", "..", "test-results", "perf");

let vaultDir: string | null = process.env["PERF_VAULT"] ?? null;
function perfVault(): string {
  if (vaultDir === null) {
    vaultDir = join(mkdtempSync(join(tmpdir(), "perf-vault-")), "vault");
    // Dates around the machine's today, so Today and Upcoming are full.
    writePerfVault(vaultDir, { ...DEFAULT_OPTIONS, today: new Date().toISOString().slice(0, 10) });
  }
  return vaultDir;
}

interface Sample {
  readonly first: number | null;
  readonly settled: number | null;
  readonly longest: number;
  readonly mutations: number;
  readonly timedOut: boolean;
  readonly commits: number | null;
  readonly rendered: number | null;
  readonly mounted: number | null;
  readonly error?: string;
}

interface Measure {
  /** The events whose first starts the clock. */
  readonly events: readonly string[];
  /** The input, through the driver (real input events). */
  readonly act: (i: number) => Promise<void>;
  /** Untimed set-up before each repetition (put the page back, choose the target). */
  readonly before?: (i: number) => Promise<void>;
  /** Untimed after each repetition. */
  readonly after?: (i: number) => Promise<void>;
  /** A CSS selector (document and shadow roots) that matches once the interaction's result is there. */
  readonly done?: string;
  readonly reps?: number;
  /** How long the page must not change to count as settled (default 150 ms). */
  readonly quietMs?: number;
  readonly warmup?: number;
}

const round = (n: number) => Math.round(n * 10) / 10;
function quantile(values: readonly number[], q: number): number {
  const sorted = [...values].sort((a, b) => a - b);
  if (sorted.length === 0) return NaN;
  return sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? NaN;
}

/**
 * R-3.6.154's budgets, by the case's name: median and 95th percentile of "settled" (input to the
 * frame after the page stopped changing, so the wait for that frame is in it), and for a write the
 * row shows at once, of "first" (input to the frame after the first change). The first match wins;
 * a case no pattern names has no budget (it is measured and reported only). Where a budget is
 * above R-3.6.154's target, the spec names the case, what it measured and why (2026-12-04).
 */
interface Budget {
  readonly median: number;
  readonly p95: number;
  /** For a write shown at once: its first frame. */
  readonly first?: { readonly median: number; readonly p95: number };
}
interface FrameBudget {
  /** No frame longer than this… */
  readonly max: number;
  /** …and half of them no longer than this. */
  readonly median: number;
}
const BUDGETS: readonly (readonly [RegExp, Budget])[] = [
  // A moved highlight, hover feedback, a menu or dialog opened by key: the next frame, the one
  // after at the 95th percentile (the desktop under Xvfb's software painting carries about a frame).
  [/hover over a row|hover a row|select a row|select the next row|status menu|row menu|edit title|due-date dialog|type in the title|Context menu|Quick capture|Vault menu|"…" menu|outline toggle|find \(Mod\+F\) open|expand\/collapse a folder|sidebar tab/, { median: 40, p95: 60 }],
  // A new line in a 2,000-line note: 31–45 ms median on the desktop across runs (the spec says why).
  [/Editor.*Enter/, { median: 50, p95: 70 }],
  // Typing in a long note or a field: the change on the next frame or the one after.
  [/Editor.*(type a character|Backspace|table cell|type in find)/, { median: 40, p95: 60 }],
  // A write the row shows at once (R-3.6.154): its first frame, and the list as the core has it.
  [/tick|priority/, { median: 250, p95: 400, first: { median: 70, p95: 120 } }],
  // A long note, a tab or the split view on one.
  [/2,000-line note|two notes|Tabs: switch|Split view|tables and 6 embeds/, { median: 250, p95: 400 }],
  // Searching as it is typed: no pause after the typing; while a search runs, the next waits.
  [/type a search|type a query/, { median: 100, p95: 350 }],
  // A link's card: its 250 ms delay (CARD_DELAY_MS) is in it.
  [/link\]\] until its card/, { median: 350, p95: 400 }],
  // A list of thousands of rows shown or filtered (over R-3.6.154's 50 / 100: the spec says why).
  [/nav: (sidebar Today|Views page|Projects page to)|status filter|Assigned to filter|fold\/unfold/, { median: 150, p95: 250 }],
  // The detail panel (over R-3.6.154's 50 / 100 on the desktop: the spec says why).
  [/detail panel|meta line/, { median: 120, p95: 150 }],
  // A click, a page, a dialog or panel opened.
  // A page opened from the sidebar (WebKit: up to about 160 ms at p95 when the web build's look for
  // outside changes, every 3 s, lands during it; the spec says why).
  [/Page: open/, { median: 50, p95: 200 }],
  [/nav:|Insights: switch|One field: open|version history|fold\/unfold/, { median: 50, p95: 100 }],
];
/** Frames while scrolling or dragging, and while typing in bursts with saves between. */
const FRAME_BUDGETS: readonly (readonly [RegExp, FrameBudget])[] = [
  // Over R-3.6.154's 50 ms on the web: a save of a 2,000-line note runs on the page's thread there.
  [/type in bursts/, { max: 150, median: 20 }],
  // A drag's first frame takes the drag's start (the dragged row, the handle's state): about 70 ms.
  [/drag/, { max: 80, median: 20 }],
  [/./, { max: 50, median: 20 }],
];
const frameBudgetOf = (name: string): FrameBudget => FRAME_BUDGETS.find(([pattern]) => pattern.test(name))?.[1] ?? { max: 50, median: 20 };

const budgetOf = (name: string): Budget | null => BUDGETS.find(([pattern]) => pattern.test(name))?.[1] ?? null;

/** The harness for one launched app. */
function harness(app: AppDriver, project: string, area: string) {
  /** The cases over their budget, said at the end of the test. */
  const over: string[] = [];
  mkdirSync(RESULTS, { recursive: true });
  const file = join(RESULTS, `${project}.jsonl`);
  const install = () => app.evaluate<boolean>(PROBE_SOURCE);
  /** Where to point at the n-th match: its centre (at most 40 px in), or `dx` px from its left edge (negative: its right). */
  const at = async (selector: string, n = 0, dx?: number) => {
    await install();
    const point = await app.evaluate<{ x: number; y: number } | null>(`return window.__perf.at(${JSON.stringify(selector)}, ${String(n)}, ${dx === undefined ? "undefined" : String(dx)});`);
    if (point === null) throw new Error(`nothing at ${selector} [${String(n)}]`);
    return point;
  };
  const count = async (selector: string) => {
    await install();
    return app.evaluate<number>(`return window.__perf.count(${JSON.stringify(selector)});`);
  };
  const waitFor = async (selector: string, timeoutMs = 60_000) => {
    const end = Date.now() + timeoutMs;
    while (Date.now() < end) {
      if ((await count(selector)) > 0) return;
      await new Promise((r) => setTimeout(r, 100));
    }
    throw new Error(`timed out waiting for ${selector}`);
  };
  const waitGone = async (selector: string, timeoutMs = 20_000) => {
    const end = Date.now() + timeoutMs;
    while (Date.now() < end) {
      if ((await count(selector)) === 0) return;
      await new Promise((r) => setTimeout(r, 50));
    }
    throw new Error(`timed out waiting for ${selector} to go`);
  };
  const frames = (n: number) => app.evaluate<boolean>(`return window.__perf.frames(${String(n)});`);
  /** Untimed: lets the page finish what it was doing. */
  const idle = async (ms = 120) => {
    await new Promise((r) => setTimeout(r, ms));
    await install();
    await frames(2);
  };
  const go = async (hash: string, ready: string) => {
    await app.evaluate(`location.hash = ${JSON.stringify(hash)}; return true;`);
    await waitFor(ready);
    await idle(400);
  };
  const clickSel = async (selector: string, n = 0, dx?: number) => {
    const p = await at(selector, n, dx);
    if (process.env["PERF_DEBUG"] === "1") {
      const hit = await app.evaluate<string>(`const e = document.elementFromPoint(${String(p.x)}, ${String(p.y)}); return e ? e.outerHTML.slice(0, 160) : "nothing";`);
      process.stdout.write(`click ${selector} at ${JSON.stringify(p)} hits ${hit} (${await app.hash()})\n`);
    }
    await app.clickAt(p.x, p.y);
  };
  const clickText = async (selector: string, text: string) => {
    await install();
    const p = await app.evaluate<{ x: number; y: number } | null>(`return window.__perf.atText(${JSON.stringify(selector)}, ${JSON.stringify(text)});`);
    if (p === null) throw new Error(`no ${selector} saying ${text}`);
    await app.clickAt(p.x, p.y);
  };
  const moveSel = async (selector: string, n = 0) => {
    const p = await at(selector, n);
    await app.moveAt(p.x, p.y);
  };

  const record = (name: string, samples: readonly Sample[], extra: Record<string, unknown> = {}) => {
    const ok = samples.filter((s) => s.error === undefined && s.settled !== null);
    const settled = ok.map((s) => s.settled ?? 0);
    const first = ok.map((s) => s.first).filter((v): v is number => v !== null);
    const counted = samples.find((s) => s.commits !== null);
    const line = {
      area,
      name,
      project,
      n: ok.length,
      errors: samples.filter((s) => s.error !== undefined).map((s) => s.error),
      timedOut: samples.filter((s) => s.timedOut).length,
      settledMedian: round(quantile(settled, 0.5)),
      settledP95: round(quantile(settled, 0.95)),
      firstMedian: first.length === 0 ? null : round(quantile(first, 0.5)),
      firstP95: first.length === 0 ? null : round(quantile(first, 0.95)),
      longestFrameMax: round(Math.max(0, ...ok.map((s) => s.longest))),
      mutationsMedian: quantile(
        ok.map((s) => s.mutations),
        0.5,
      ),
      commits: counted?.commits ?? null,
      rendered: counted?.rendered ?? null,
      mounted: counted?.mounted ?? null,
      all: settled.map(round),
      ...extra,
    };
    appendFileSync(file, `${JSON.stringify(line)}\n`);
    const budget = budgetOf(name);
    if (line.errors.length > 0) over.push(`${name}: ${String(line.errors[0])}`);
    else if (budget !== null) {
      if (line.settledMedian > budget.median || line.settledP95 > budget.p95)
        over.push(`${name}: ${String(line.settledMedian)} / ${String(line.settledP95)} ms over ${String(budget.median)} / ${String(budget.p95)}`);
      const first = budget.first;
      if (first !== undefined && ((line.firstMedian ?? Infinity) > first.median || (line.firstP95 ?? Infinity) > first.p95))
        over.push(`${name}: first frame ${String(line.firstMedian)} / ${String(line.firstP95)} ms over ${String(first.median)} / ${String(first.p95)}`);
    }
    process.stdout.write(
      `[perf ${project}] ${name.padEnd(42)} settled ${String(line.settledMedian).padStart(7)} / p95 ${String(line.settledP95).padStart(7)} ms` +
        `  first ${String(line.firstMedian).padStart(7)}  longest ${String(line.longestFrameMax).padStart(6)}  mut ${String(line.mutationsMedian).padStart(5)}` +
        (line.rendered === null ? "" : `  rendered ${String(line.rendered)} (+${String(line.mounted)} mounted, ${String(line.commits)} commits)`) +
        `${line.errors.length > 0 ? `  ERRORS ${String(line.errors.length)}: ${String(line.errors[0])}` : ""}${line.timedOut > 0 ? `  TIMEDOUT ${String(line.timedOut)}` : ""}\n`,
    );
  };

  const one = async (m: Measure, i: number, react: boolean): Promise<Sample> => {
    await m.before?.(i);
    await install();
    await app.evaluate(`return window.__perf.arm(${JSON.stringify({ events: m.events, quietMs: m.quietMs ?? 150, done: m.done ?? null, react })});`);
    await m.act(i);
    const sample = await app.evaluate<Sample>("return window.__perf.collect();");
    await m.after?.(i);
    return sample;
  };

  const measure = async (name: string, m: Measure) => {
    if (ONLY !== null && !ONLY.test(name)) return;
    const samples: Sample[] = [];
    try {
      for (let w = 0; w < (m.warmup ?? 1); w++) await one(m, w, false);
      const reps = m.reps ?? REPS;
      for (let i = 0; i < reps; i++) samples.push(await one(m, i + (m.warmup ?? 1), false));
      // One more, counting React's work (web only; the hook is not there on the desktop).
      if (app.kind === "web") {
        const counted = await one(m, reps + (m.warmup ?? 1), true);
        samples.push({ ...counted, settled: null });
      }
    } catch (error) {
      samples.push({ first: null, settled: null, longest: 0, mutations: 0, timedOut: false, commits: null, rendered: null, mounted: null, error: String(error).slice(0, 300) });
    }
    // The counted run is not among the timed ones.
    record(
      name,
      samples.filter((s) => s.settled !== null || s.error !== undefined),
      {
        ...(samples.at(-1)?.commits === null || samples.at(-1)?.commits === undefined
          ? {}
          : { commits: samples.at(-1)?.commits, rendered: samples.at(-1)?.rendered, mounted: samples.at(-1)?.mounted }),
      },
    );
  };

  /** Frame times while `run` drives the page: for drags and scrolls (60 fps is 16.7 ms a frame). */
  const frameRun = async (name: string, run: () => Promise<void>) => {
    if (ONLY !== null && !ONLY.test(name)) return;
    try {
      await install();
      await app.evaluate("return window.__perf.framesStart();");
      await run();
      const f = await app.evaluate<number[]>("return window.__perf.framesStop();");
      const line = {
        area,
        name,
        project,
        kind: "frames",
        frames: f.length,
        median: round(quantile(f, 0.5)),
        p95: round(quantile(f, 0.95)),
        max: round(Math.max(0, ...f)),
        over33: f.filter((x) => x > 33.4).length,
      };
      appendFileSync(file, `${JSON.stringify(line)}\n`);
      const frames = frameBudgetOf(name);
      if (line.max > frames.max || line.median > frames.median) over.push(`${name}: frames median ${String(line.median)}, max ${String(line.max)} ms over ${String(frames.median)} / ${String(frames.max)}`);
      process.stdout.write(
        `[perf ${project}] ${name.padEnd(42)} frames ${String(line.frames)}: median ${String(line.median)} / p95 ${String(line.p95)} / max ${String(line.max)} ms, ${String(line.over33)} over 33 ms\n`,
      );
    } catch (error) {
      appendFileSync(file, `${JSON.stringify({ area, name, project, kind: "frames", error: String(error).slice(0, 300) })}\n`);
      process.stdout.write(`[perf ${project}] ${name} ERROR ${String(error).slice(0, 200)}\n`);
      over.push(`${name}: ${String(error).slice(0, 200)}`);
    }
  };

  /** Fails the test when a case went over its budget or failed (PERF_ASSERT=0: report only). */
  const assertBudgets = () => {
    if (process.env["PERF_ASSERT"] === "0") return;
    expect(over, `over budget (R-3.6.154) in ${project}`).toEqual([]);
  };
  return { at, count, waitFor, waitGone, idle, go, clickSel, clickText, moveSel, measure, frameRun, install, assertBudgets };
}

const launchOptions = (): LaunchOptions => ({ vaultDir: perfVault(), initScript: REACT_HOOK_SOURCE });

/** Opens the app on the large vault, room for two panes, and waits for the Today list. */
async function start(launch: (options?: LaunchOptions) => Promise<{ app: AppDriver; page?: Page }>, project: string, area: string) {
  const { app, page } = await launch(launchOptions());
  await app.resize(1440, 900);
  const h = harness(app, project, area);
  await h.go(formatHash({ section: "today" }), ".task-list [role=treeitem]");
  return { app, h, page };
}

interface CpuProfile {
  readonly nodes: readonly { readonly id: number; readonly callFrame: { readonly functionName: string; readonly url: string; readonly lineNumber: number }; readonly hitCount?: number }[];
  readonly startTime: number;
  readonly endTime: number;
  readonly samples?: readonly number[];
  readonly timeDeltas?: readonly number[];
}

/** Self time by function (name, file, line) and by kind (React DOM, the WASM core, the app, GC, idle), in ms. */
function summarise(profile: CpuProfile) {
  const self = new Map<number, number>();
  const samples = profile.samples ?? [];
  const deltas = profile.timeDeltas ?? [];
  // Each sample's time is the delta to the next one.
  samples.forEach((id, i) => self.set(id, (self.get(id) ?? 0) + (deltas[i + 1] ?? 0) / 1000));
  const byFunction = new Map<string, number>();
  const byKind = new Map<string, number>();
  for (const node of profile.nodes) {
    const ms = self.get(node.id) ?? 0;
    if (ms === 0) continue;
    const { functionName, url, lineNumber } = node.callFrame;
    const file = url.split("/").pop() ?? url;
    const key = `${functionName || "(anonymous)"} ${file}:${String(lineNumber + 1)}`;
    byFunction.set(key, (byFunction.get(key) ?? 0) + ms);
    const kind = url.startsWith("wasm://") || file.endsWith(".wasm")
      ? "wasm core"
      : functionName.startsWith("(")
        ? functionName
        : /react-dom|scheduler/.test(url) || /^(beginWork|completeWork|commit|reconcile|performUnitOfWork|workLoop|renderWith|updateFunctionComponent|flushPassive|recursivelyTraverse)/.test(functionName)
          ? "react"
          : url === ""
            ? "native"
            : "app js";
    byKind.set(kind, (byKind.get(kind) ?? 0) + ms);
  }
  const top = (m: Map<string, number>, n: number) =>
    [...m]
      .sort((a, b) => b[1] - a[1])
      .slice(0, n)
      .map(([k, v]) => [k, Math.round(v * 10) / 10] as const);
  return { totalMs: Math.round((profile.endTime - profile.startTime) / 100) / 10, byKind: top(byKind, 12), byFunction: top(byFunction, 30) };
}

const ROW = ".task-list [role=treeitem]";
const PROJECT_KEY = "website0";
const BY_PROJECT = formatHash({ section: "views", path: "views/By project.md" });
const LONG_NOTE = "Reference/Long documents/Long reference document 1.md";

test("tasks: selection, keys, ticking, editing, menus, filters, folds, drags", async ({ launch }, testInfo) => {
  const { app, h } = await start(launch, testInfo.project.name, "tasks");

  // Nothing done: what the app does on its own (the web build's refresh every 3 s, polls).
  await h.idle(2000);
  await h.frameRun("Idle on Today for 10 s", async () => {
    await new Promise((r) => setTimeout(r, 10_000));
  });

  // --- Navigation between task places (sidebar links) ---
  const places = ["today", "upcoming", "inbox"] as const;
  await h.measure("nav: sidebar Today/Upcoming/Inbox", {
    events: ["pointerdown"],
    before: async (i) => {
      // From the place before it in the cycle.
      await h.go(formatHash({ section: places[i % 3] ?? "today" }), "main h1");
    },
    act: (i) => h.clickSel(`.nav__item[href="${formatHash({ section: places[(i + 1) % 3] ?? "today" })}"]`),
  });
  await h.measure("nav: Views page to the By project view (~4k rows)", {
    events: ["pointerdown"],
    reps: Math.min(REPS, 8),
    quietMs: 300,
    before: () => h.go(formatHash({ section: "views" }), `main a[href="${BY_PROJECT}"]`),
    act: () => h.clickSel(`main a[href="${BY_PROJECT}"]`),
  });
  await h.measure("nav: Projects page to a project (~250 rows)", {
    events: ["pointerdown"],
    reps: Math.min(REPS, 8),
    quietMs: 300,
    before: () => h.go(formatHash({ section: "projects" }), `main a[href^="${formatHash({ section: "projects", key: PROJECT_KEY })}"]`),
    act: () => h.clickSel(`main a[href^="${formatHash({ section: "projects", key: PROJECT_KEY })}"]`),
  });
  await h.measure("nav: sidebar Projects page", {
    events: ["pointerdown"],
    reps: Math.min(REPS, 8),
    quietMs: 300,
    before: () => h.go(formatHash({ section: "inbox" }), "main h1"),
    act: () => h.clickSel(`.nav a[href="${formatHash({ section: "projects" })}"]`),
  });
  await h.measure("nav: sidebar tab Tasks/Notes", {
    events: ["pointerdown"],
    act: (i) => h.clickSel(`.sidebar__tabs [role=tab]`, i % 2 === 0 ? 1 : 0),
  });

  for (const [label, hash] of [
    ["Today", formatHash({ section: "today" })],
    ["By project", BY_PROJECT],
  ] as const) {
    await h.go(hash, ROW);
    await h.clickSel(".sidebar__tabs [role=tab]", 0);
    await h.idle(300);
    // --- Selection by click and by key ---
    // On the row's own padding: only selects (the title edits, the meta line opens the details).
    await h.measure(`${label}: select a row by click (its free space)`, {
      events: ["pointerdown"],
      act: (i) => h.clickSel(`${ROW} .task`, 2 + (i % 6), 3),
    });
    await h.measure(`${label}: click the meta line (selects, opens details)`, {
      events: ["pointerdown"],
      reps: Math.min(REPS, 8),
      act: (i) => h.clickSel(`${ROW} .task__meta`, 2 + (i % 6)),
    });
    if ((await h.count("aside.detail")) > 0) {
      await h.clickSel(`aside.detail button[aria-label="Close details"]`);
      await h.idle(300);
    }
    await h.measure(`${label}: select the next row (ArrowDown)`, {
      events: ["keydown"],
      before: async (i) => {
        if (i === 0) await h.clickSel(`${ROW} .task`, 1, 3);
        if (i % 8 === 0) await h.clickSel(`${ROW} .task`, 1, 3);
      },
      act: () => app.press("ArrowDown"),
    });
    await h.measure(`${label}: hover over a row`, {
      events: ["pointerover", "mouseover"],
      before: async () => {
        await app.moveAt(2, 2);
        await h.idle();
      },
      act: (i) => h.moveSel(`${ROW} .task__title`, 3 + (i % 5)),
    });
    // --- Menus and dialogs on the selected row ---
    await h.measure(`${label}: status menu (s) open`, {
      events: ["keydown"],
      before: () => h.clickSel(`${ROW} .task`, 2, 3),
      act: () => app.press("s"),
      after: async () => {
        await app.press("Escape");
        await h.idle();
      },
    });
    await h.measure(`${label}: row menu (Shift+F10) open`, {
      events: ["keydown"],
      before: () => h.clickSel(`${ROW} .task`, 2, 3),
      act: () => app.press("Shift+F10"),
      after: async () => {
        await app.press("Escape");
        await h.idle();
      },
    });
    await h.measure(`${label}: edit title (e) open`, {
      events: ["keydown"],
      before: () => h.clickSel(`${ROW} .task`, 3, 3),
      act: () => app.press("e"),
      after: async () => {
        await app.press("Escape");
        await h.idle();
      },
    });
    await h.measure(`${label}: type in the title field`, {
      events: ["keydown"],
      before: async (i) => {
        if (i % 6 === 0) {
          await app.press("Escape");
          await h.clickSel(`${ROW} .task`, 3, 3);
          await app.press("e");
          await h.waitFor(`${ROW} input`);
          await h.idle();
        }
      },
      act: () => app.press("a"),
      after: async (i) => {
        if (i % 6 === 5) await app.press("Escape");
      },
    });
    await app.press("Escape");
    await h.idle();
    await h.measure(`${label}: due-date dialog (d) open`, {
      events: ["keydown"],
      before: () => h.clickSel(`${ROW} .task`, 2, 3),
      act: () => app.press("d"),
      after: async () => {
        await app.press("Escape");
        await h.idle();
      },
    });
  }

  // --- Detail panel open and close (by the row's "Open details" button) ---
  await h.go(formatHash({ section: "today" }), ROW);
  await h.measure("Today: detail panel open (button)", {
    events: ["pointerdown"],
    before: async () => {
      if ((await h.count("aside.detail")) > 0) {
        await h.clickSel(`aside.detail button[aria-label="Close details"]`);
        await h.waitGone("aside.detail");
      }
      await h.moveSel(`${ROW} .task__title`, 2);
      await h.idle();
    },
    act: () => h.clickSel(`${ROW} .task__actions button[aria-label^="Details of"]`, 2),
    done: "aside.detail",
  });
  await h.measure("Today: detail panel switch to another task", {
    events: ["pointerdown"],
    before: async (i) => {
      await h.moveSel(`${ROW} .task__title`, 3 + (i % 3));
      await h.idle();
    },
    act: (i) => h.clickSel(`${ROW} .task__actions button[aria-label^="Details of"]`, 3 + (i % 3)),
  });

  // --- Filters ---
  await h.go(BY_PROJECT, ROW);
  const choices = ["open", "done", "all"];
  await h.measure("By project: status filter Open/Done/All", {
    events: ["pointerdown"],
    reps: Math.min(REPS, 9),
    act: (i) => h.clickSel(`.segmented input[value="${choices[(i + 1) % 3] ?? "open"}"] + span`),
  });
  await h.clickSel(`.segmented input[value="open"] + span`);
  await h.idle(500);
  const assignees = ["sam", "mia", ""];
  await h.measure("By project: Assigned to filter", {
    events: ["input", "change"],
    reps: Math.min(REPS, 9),
    act: async (i) => {
      const value = assignees[i % 3] ?? "";
      // The select's own change, as the picker sends it: a real <select> popup can't be driven alike on both.
      await app.evaluate(
        `const s = document.querySelector('.assign-filter__select'); const o = [...s.options].find((o) => o.value.includes(${JSON.stringify(value)}) && (${JSON.stringify(value)} !== '' || o.index === 0)); s.value = o.value; s.dispatchEvent(new Event('input', { bubbles: true })); s.dispatchEvent(new Event('change', { bubbles: true })); return true;`,
      );
    },
  });
  await app.evaluate(`const s = document.querySelector('.assign-filter__select'); s.value = s.options[0].value; s.dispatchEvent(new Event('change', { bubbles: true })); return true;`);
  await h.idle(500);

  // --- Folds, ticking, priority (core writes) on a project ---
  await h.go(formatHash({ section: "projects", key: PROJECT_KEY }), ROW);
  await h.measure("Project: fold/unfold a parent (chevron)", {
    events: ["pointerdown"],
    act: () => h.clickSel(`${ROW} .task__fold:not(.task__fold--leaf)`, 0),
  });
  await h.measure("Project: tick and untick a task (x)", {
    events: ["keydown"],
    quietMs: 250,
    before: async (i) => {
      if (i === 0) await h.clickSel(`.segmented input[value="all"] + span`);
      await h.idle(300);
      await h.clickSel(`${ROW} .task`, 4, 3);
    },
    act: () => app.press("x"),
  });
  await h.measure("Project: tick by clicking the checkbox", {
    events: ["pointerdown"],
    quietMs: 250,
    before: () => h.idle(300),
    act: () => h.clickSel(`${ROW} .task__check`, 5),
  });
  await h.measure("Project: priority (1/2/3)", {
    events: ["keydown"],
    quietMs: 250,
    before: () => h.clickSel(`${ROW} .task`, 6, 3),
    act: (i) => app.press(String(1 + (i % 3))),
  });
  await h.clickSel(`.segmented input[value="open"] + span`);
  await h.idle(500);

  // --- Scrolling the long list (By project, windowed) ---
  await h.go(BY_PROJECT, ROW);
  await h.frameRun("By project: scroll the list (40 px a frame, 4 s)", async () => {
    await app.evaluate(`
      const list = document.querySelector('.task-list');
      let p = list.parentElement; while (p && !['auto','scroll'].includes(getComputedStyle(p).overflowY)) p = p.parentElement;
      const scroller = p || document.scrollingElement;
      return new Promise((resolve) => { const end = performance.now() + 4000; const step = () => { scroller.scrollTop += 40; if (performance.now() < end) requestAnimationFrame(step); else resolve(true); }; requestAnimationFrame(step); });
    `);
  });

  // --- Drag a row to another day (Upcoming) ---
  await h.go(formatHash({ section: "upcoming" }), ROW);
  await h.frameRun("Upcoming: drag a row over the list", async () => {
    const from = await h.at(`${ROW} .task__title`, 1);
    const points = Array.from({ length: 80 }, (_, i) => ({ x: from.x + 10, y: from.y + i * 6 }));
    await app.drag(points, 8);
  });
  h.assertBudgets();
});

test("notes and editor: tree, opening, typing, hover cards, find, outline, tabs, split", async ({ launch }, testInfo) => {
  const { app, h } = await start(launch, testInfo.project.name, "notes");
  const TREE = ".sidebar .tree__list [role=treeitem]";
  await h.clickSel(".sidebar__tabs [role=tab]", 1);
  await h.waitFor(TREE);
  await h.idle(500);
  await h.measure("Notes tree: expand/collapse a folder", {
    events: ["pointerdown"],
    act: () => h.clickSel(`.sidebar .tree__toggle`, 1),
  });
  await h.measure("Notes tree: hover a row", {
    events: ["pointerover", "mouseover"],
    before: async () => {
      await app.moveAt(2, 2);
      await h.idle();
    },
    act: (i) => h.moveSel(TREE, 1 + (i % 4)),
  });
  // Open a note by its route: two notes in turn (the tree's rows move as folders open).
  const notes = [LONG_NOTE, "Inbox.md"];
  await h.measure("Note: open a 2,000-line note (route)", {
    events: ["hashchange"],
    reps: Math.min(REPS, 8),
    quietMs: 300,
    before: async () => {
      await h.go(formatHash({ section: "today" }), "main h1");
    },
    act: async () => {
      await app.evaluate(`location.hash = ${JSON.stringify(formatHash({ section: "notes", path: LONG_NOTE }))}; return true;`);
    },
  });
  await h.measure("Note: switch between two notes (route)", {
    events: ["hashchange"],
    reps: Math.min(REPS, 10),
    quietMs: 300,
    act: async (i) => {
      await app.evaluate(`location.hash = ${JSON.stringify(formatHash({ section: "notes", path: notes[i % 2] ?? LONG_NOTE }))}; return true;`);
    },
  });
  await h.go(formatHash({ section: "notes", path: LONG_NOTE }), ".cm-content");
  await h.idle(1000);
  const typingPlace = async () => {
    // Into the note, below its first screen's top: a click on the 15th line drawn.
    await h.clickSel(".cm-line", 15);
    await app.press("End");
    await h.idle();
  };
  await typingPlace();
  await h.measure("Editor (2,000 lines): type a character", {
    events: ["keydown"],
    reps: Math.max(REPS, 30),
    quietMs: 100,
    act: () => app.press("a"),
  });
  await h.measure("Editor (2,000 lines): Enter (new line)", {
    events: ["keydown"],
    quietMs: 100,
    act: () => app.press("Enter"),
  });
  await h.measure("Editor (2,000 lines): Backspace", {
    events: ["keydown"],
    reps: Math.max(REPS, 30),
    quietMs: 100,
    act: () => app.press("Backspace"),
  });
  // Typing as a person does: bursts of keys about 100 ms apart, with pauses over the save delay
  // (800 ms), so the saves and what each save reloads land while typing goes on.
  await h.frameRun("Editor (2,000 lines): type in bursts for ~8 s (saves included)", async () => {
    for (let burst = 0; burst < 4; burst++) {
      for (let k = 0; k < 12; k++) {
        await app.press("abcdefghijkl"[k] ?? "a");
        await new Promise((r) => setTimeout(r, 100));
      }
      await new Promise((r) => setTimeout(r, 1000));
    }
  });
  await h.frameRun("Editor (2,000 lines): scroll (60 px a frame, 4 s)", async () => {
    await app.evaluate(`
      let host = null; for (const el of document.querySelectorAll('*')) if (el.shadowRoot && el.shadowRoot.querySelector('.cm-scroller')) { host = el; break; }
      const root = host ? host.shadowRoot : document;
      let s = root.querySelector('.cm-scroller');
      if (s && s.scrollHeight <= s.clientHeight + 1) { let p = s.parentElement || host; while (p && !['auto','scroll'].includes(getComputedStyle(p).overflowY)) p = p.parentElement; s = p || document.scrollingElement; }
      return new Promise((resolve) => { const end = performance.now() + 4000; const step = () => { s.scrollTop += 60; if (performance.now() < end) requestAnimationFrame(step); else resolve(true); }; requestAnimationFrame(step); });
    `);
  });
  await h.go(formatHash({ section: "notes", path: LONG_NOTE }), ".cm-content");
  await h.idle(500);
  // Link hover cards: the card opens after its delay (CARD_DELAY_MS), so this includes it.
  await h.measure("Editor: hover a [[link]] until its card shows", {
    events: ["pointerover", "mouseover", "pointermove", "mousemove"],
    quietMs: 200,
    reps: Math.min(REPS, 8),
    before: async () => {
      await app.moveAt(5, 450);
      await h.idle(500);
    },
    act: async () => h.moveSel(".cm-content .cm-link, .cm-content [class*=link]", 3),
    done: ".link-card",
  });
  await app.moveAt(5, 450);
  await h.idle(500);
  await typingPlace();
  await h.measure("Editor: find (Mod+F) open", {
    events: ["keydown"],
    reps: Math.min(REPS, 8),
    act: () => app.press(`${MOD}+f`),
    after: async () => {
      await app.press("Escape");
      await h.idle();
    },
  });
  await app.press(`${MOD}+f`);
  await h.idle(300);
  await h.measure("Editor: type in find", {
    events: ["keydown"],
    reps: Math.min(REPS, 10),
    act: (i) => app.press("abcdefghij"[i % 10] ?? "a"),
  });
  await app.press("Escape");
  await h.idle();

  // --- Tables and note embeds ---
  const TABLES = "Reference/Tables and embeds.md";
  await h.measure("Note: open a note with 6 tables and 6 embeds (route)", {
    events: ["hashchange"],
    reps: Math.min(REPS, 8),
    quietMs: 300,
    before: () => h.go(formatHash({ section: "notes", path: "Inbox.md" }), ".cm-content"),
    act: () => app.evaluate(`location.hash = ${JSON.stringify(formatHash({ section: "notes", path: TABLES }))}; return true;`).then(() => undefined),
  });
  await h.go(formatHash({ section: "notes", path: TABLES }), ".cm-table");
  await h.idle(500);
  await h.clickSel(".cm-table__content", 6);
  await app.press("End");
  await h.idle();
  await h.measure("Editor: type in a table cell", {
    events: ["keydown"],
    reps: Math.max(REPS, 20),
    quietMs: 100,
    act: () => app.press("a"),
  });
  await h.measure("Editor: Backspace in a table cell", {
    events: ["keydown"],
    reps: Math.max(REPS, 20),
    quietMs: 100,
    act: () => app.press("Backspace"),
  });

  // --- Tabs and split ---
  await h.go(formatHash({ section: "notes", path: LONG_NOTE }), ".cm-content");
  await h.idle(500);
  await h.measure("Split view open/close (Mod+\\), the 2,000-line note", {
    events: ["keydown"],
    reps: Math.min(REPS, 8),
    quietMs: 300,
    before: () => typingPlace(),
    act: () => app.press(`${MOD}+\\`),
  });
  // A second tab (Inbox) beside the long note, so Ctrl+Tab has somewhere to go.
  await h.go(formatHash({ section: "notes", path: LONG_NOTE }), ".cm-content");
  await runCommand(app, "Duplicate tab", "Duplicate tab");
  await h.idle(300);
  await h.go(formatHash({ section: "notes", path: "Inbox.md" }), ".cm-content");
  await h.measure("Tabs: switch tab by click, a long note and a short one", {
    events: ["pointerdown"],
    reps: Math.min(REPS, 8),
    quietMs: 300,
    act: (i) => h.clickSel(".tabstrip__tab", i % 2),
  });
  // Desktop: what keeping a pane's last tabs drawn costs (R-3.6.154, KEPT_TABS): the web
  // process's resident memory with one long note open, then with four long notes kept.
  if (app.kind === "desktop") {
    const rss = () => (execFileSync("ps", ["-C", "WebKitWebProcess", "-o", "rss="], { encoding: "utf8" }).split("\n").map(Number).filter((n) => n > 0).reduce((a, b) => a + b, 0));
    await h.idle(1500);
    const before = rss();
    const longs = [1, 2, 3].map((n) => `Reference/Long documents/Long reference document ${String(n)}.md`).concat(["Reference/Tables and embeds.md"]);
    for (const path of longs) {
      await runCommand(app, "Duplicate tab", "Duplicate tab");
      await h.go(formatHash({ section: "notes", path }), ".cm-content");
      await h.idle(800);
    }
    await h.idle(1500);
    const after = rss();
    appendFileSync(join(RESULTS, `${testInfo.project.name}.jsonl`), `${JSON.stringify({ area: "notes", name: "Memory: four long notes kept in tabs", project: testInfo.project.name, kind: "memory", beforeKb: before, afterKb: after, addedMb: Math.round((after - before) / 1024) })}\n`);
    process.stdout.write(`[perf desktop] web process memory: ${String(Math.round(before / 1024))} MB with one long note, ${String(Math.round(after / 1024))} MB with four kept\n`);
  }
  await h.go(formatHash({ section: "notes", path: LONG_NOTE }), ".cm-content");
  await h.frameRun("Sidebar edge: drag to resize", async () => {
    const edge = await h.at(".sidebar-handle");
    const points = Array.from({ length: 100 }, (_, i) => ({ x: edge.x + Math.sin(i / 8) * 120, y: edge.y }));
    await app.drag(points, 8);
  });
  h.assertBudgets();
});

test("pages: one field, search, Insights, Agents, Changes, history, Settings, menus, capture", async ({ launch }, testInfo) => {
  const { app, h } = await start(launch, testInfo.project.name, "pages");
  // --- The one field ---
  await h.measure("One field: open (click) and Escape", {
    events: ["pointerdown"],
    act: () => h.clickSel(".sidebar__palette"),
    after: async () => {
      await app.press("Escape");
      await h.idle();
    },
  });
  await h.clickSel(".sidebar__palette");
  await h.idle(300);
  const word = "quarterly";
  /** A word typed a key at a time into a search field, cleared after each word. */
  const typing: Measure = {
    events: ["keydown"],
    reps: Math.min(REPS, 18),
    quietMs: 250,
    act: (i) => app.press(word[i % word.length] ?? "q"),
    after: async (i) => {
      if (i % word.length === word.length - 1) {
        await app.press(`${MOD}+a`);
        await app.press("Backspace");
        await h.idle(400);
      }
    },
  };
  await h.measure("One field: type a search, a key", typing);
  await app.press("Escape");
  await h.idle();
  // --- Pages from the sidebar ---
  const pages: [string, string, string][] = [
    ["Insights (graph)", formatHash({ section: "insights" }), `.nav__item[href="${formatHash({ section: "insights" })}"]`],
    ["Agents", formatHash({ section: "agents" }), `.nav__item[href="${formatHash({ section: "agents" })}"]`],
    ["Changes", formatHash({ section: "changes" }), `.nav__item[href="${formatHash({ section: "changes" })}"]`],
    ["Settings", formatHash({ section: "settings" }), `.sidebar__settings`],
  ];
  for (const [name, , selector] of pages) {
    await h.measure(`Page: open ${name} from the sidebar`, {
      events: ["pointerdown"],
      reps: REPS,
      quietMs: 400,
      before: async () => {
        await h.clickSel(".sidebar__tabs [role=tab]", 0);
        await h.go(formatHash({ section: "inbox" }), "main h1");
      },
      act: () => h.clickSel(selector),
    });
  }
  await h.go(formatHash({ section: "insights" }), "main h1");
  await h.idle(2000);
  const tabs = ["notes", "tasks", "people", "graph"] as const;
  await h.measure("Insights: switch tab", {
    events: ["pointerdown"],
    reps: Math.min(REPS, 8),
    quietMs: 400,
    act: (i) => h.clickSel(`.tabs a[href="${formatHash({ section: "insights", tab: tabs[i % 4] ?? "graph" })}"]`),
  });
  // The graph lays itself out over frames (a worker streams positions to a canvas): frames while it does.
  await h.go(formatHash({ section: "inbox" }), "main h1");
  await h.frameRun("Insights: frames for 3 s after opening the graph", async () => {
    await app.evaluate(`location.hash = ${JSON.stringify(formatHash({ section: "insights", tab: "graph" }))}; return true;`);
    await new Promise((r) => setTimeout(r, 3000));
  });
  // --- Conflicts (five notes with a conflict callout) ---
  await h.measure("Page: open Conflicts (route; 5 notes with a conflict callout)", {
    events: ["hashchange"],
    reps: Math.min(REPS, 6),
    quietMs: 400,
    before: async () => {
      await h.clickSel(".sidebar__tabs [role=tab]", 0);
      await h.go(formatHash({ section: "inbox" }), "main h1");
    },
    act: () => app.evaluate(`location.hash = ${JSON.stringify(formatHash({ section: "conflicts" }))}; return true;`).then(() => undefined),
  });
  // --- The search page ---
  await h.go(formatHash({ section: "search" }), "main input.search__field");
  await h.clickSel("main input.search__field");
  await h.measure("Search page: type a query, a key", typing);
  // --- Version history of a note ---
  await h.go(formatHash({ section: "notes", path: "Inbox.md" }), ".cm-content");
  await h.measure("Note: \"…\" menu open", {
    events: ["pointerdown"],
    reps: Math.min(REPS, 6),
    act: () => h.clickSel(`button[aria-label="More for this note"]`),
    after: async () => {
      await app.press("Escape");
      await h.idle(300);
    },
  });
  await h.measure("Note: version history open (menu item)", {
    done: "aside.history",
    events: ["pointerdown"],
    reps: Math.min(REPS, 6),
    quietMs: 300,
    before: async () => {
      if ((await h.count("aside.history")) > 0) {
        await h.clickText("aside.history button", "Close history");
        await h.idle(300);
      }
      await h.clickSel(`button[aria-label="More for this note"]`);
      await h.waitFor("[role=menuitem]");
      await h.idle();
    },
    act: () => h.clickText("[role=menuitem]", "History"),
  });
  await h.measure("Note: outline toggle", {
    events: ["pointerdown"],
    reps: Math.min(REPS, 8),
    act: () => h.clickText("button", "Outline"),
  });
  // --- Menus and dialogs ---
  await h.go(formatHash({ section: "today" }), ROW);
  await h.measure("Vault menu open (Mod+Shift+O)", {
    events: ["keydown"],
    reps: Math.min(REPS, 8),
    act: () => app.press(`${MOD}+Shift+o`),
    after: async () => {
      await app.press("Escape");
      await h.idle();
    },
  });
  await h.measure("Quick capture open (q)", {
    events: ["keydown"],
    reps: Math.min(REPS, 8),
    before: () => h.clickSel(`${ROW} .task`, 1, 3),
    act: () => app.press("q"),
    after: async () => {
      await app.press("Escape");
      await h.idle();
    },
  });
  await h.measure("Context menu on a task row (right-click)", {
    events: ["pointerdown", "contextmenu"],
    reps: Math.min(REPS, 8),
    act: async () => {
      const p = await h.at(`${ROW} .task__title`, 2);
      await app.evaluate(`const el = document.elementFromPoint(${String(p.x)}, ${String(p.y)}); el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: ${String(p.x)}, clientY: ${String(p.y)}, button: 2 })); return true;`);
    },
    after: async () => {
      await app.press("Escape");
      await h.idle();
    },
  });
  h.assertBudgets();
});

// Chromium's CPU profile of the slowest interactions (PERF_PROFILE=1; names read best on a build
// without minifying: `npx vite build --minify false`): where the time goes, by function and kind.
// test-results/perf/profile-<case>.cpuprofile opens in Chrome's DevTools (Performance).
test("profile: the slowest interactions under Chromium's CPU profiler", async ({ launch }, testInfo) => {
  test.skip(process.env["PERF_PROFILE"] !== "1" || testInfo.project.name !== "web-chromium", "PERF_PROFILE=1, Chromium only");
  const { app, h, page } = await start(launch, testInfo.project.name, "profile");
  if (page === undefined) throw new Error("the web fixture gives its page");
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Profiler.enable");
  await cdp.send("Profiler.setSamplingInterval", { interval: 100 });
  const profiled = async (name: string, setup: () => Promise<void>, run: () => Promise<void>) => {
    if (ONLY !== null && !ONLY.test(name)) return;
    await setup();
    await h.idle(500);
    await cdp.send("Profiler.start");
    await run();
    await h.idle(600);
    const { profile } = (await cdp.send("Profiler.stop")) as unknown as { profile: CpuProfile };
    const slug = name.replace(/[^a-z0-9]+/gi, "-").toLowerCase();
    writeFileSync(join(RESULTS, `profile-${slug}.cpuprofile`), JSON.stringify(profile));
    const summary = summarise(profile);
    appendFileSync(join(RESULTS, "profiles.jsonl"), `${JSON.stringify({ name, ...summary })}\n`);
    process.stdout.write(
      `[profile] ${name}: ${JSON.stringify(summary.byKind)}\n  ${summary.byFunction
        .slice(0, 15)
        .map(([k, v]) => `${String(v)} ${k}`)
        .join("\n  ")}\n`,
    );
  };
  const PROJECT = formatHash({ section: "projects", key: PROJECT_KEY });
  await profiled(
    "tick 3 tasks by their checkbox (project, All)",
    async () => {
      await h.go(PROJECT, ROW);
      await h.clickSel(`.segmented input[value="all"] + span`);
    },
    async () => {
      for (let i = 0; i < 3; i++) {
        await h.clickSel(`${ROW} .task__check`, 5);
        await h.idle(400);
      }
    },
  );
  await profiled(
    "status filter To do / Done / All (By project)",
    () => h.go(BY_PROJECT, ROW),
    async () => {
      for (const v of ["done", "all", "open"]) {
        await h.clickSel(`.segmented input[value="${v}"] + span`);
        await h.idle(400);
      }
    },
  );
  await profiled(
    "sidebar Inbox, Today, Upcoming",
    () => h.go(formatHash({ section: "inbox" }), "main h1"),
    async () => {
      for (const s of ["today", "upcoming", "inbox"] as const) {
        await h.clickSel(`.nav__item[href="${formatHash({ section: s })}"]`);
        await h.idle(400);
      }
    },
  );
  await profiled(
    "select 6 rows by click (By project)",
    () => h.go(BY_PROJECT, ROW),
    async () => {
      for (let i = 0; i < 6; i++) {
        await h.clickSel(`${ROW} .task`, 2 + i, 3);
        await h.idle(150);
      }
    },
  );
  await profiled(
    "fold and unfold a parent 4 times (project)",
    () => h.go(PROJECT, ROW),
    async () => {
      for (let i = 0; i < 4; i++) {
        await h.clickSel(`${ROW} .task__fold:not(.task__fold--leaf)`, 0);
        await h.idle(200);
      }
    },
  );
  await profiled(
    "open the 2,000-line note",
    () => h.go(formatHash({ section: "inbox" }), "main h1"),
    async () => {
      await app.evaluate(`location.hash = ${JSON.stringify(formatHash({ section: "notes", path: LONG_NOTE }))}; return true;`);
      await h.waitFor(".cm-content");
      await h.idle(1500);
    },
  );
  await profiled(
    "type 20 characters in the 2,000-line note",
    async () => {
      await h.clickSel(".cm-line", 15);
      await app.press("End");
    },
    async () => {
      for (let i = 0; i < 20; i++) {
        await app.press("a");
        await new Promise((r) => setTimeout(r, 60));
      }
    },
  );
  await profiled(
    "a save of the 2,000-line note and what it reloads",
    () => h.idle(1500),
    async () => {
      await app.press("b");
      await new Promise((r) => setTimeout(r, 2000));
    },
  );
  await profiled(
    "idle 6 s on Today",
    () => h.go(formatHash({ section: "today" }), ROW),
    () => new Promise((r) => setTimeout(r, 6000)),
  );
});
