---
title: 'Graphs are drawn with d3-force in a worker, SVG locally and Canvas2D globally, without WebGL'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, dependencies]     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.37, R-3.2.40, R-3.6.125, R-3.6.126, R-3.6.127]
tests: [app/src/shell/insights/layout.test.ts, app/src/shell/insights/LocalGraph.test.tsx, app/src/shell/insights/LocalGraph.timing.test.tsx, app/src/shell/insights/InsightsPage.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 0 of docs/proposals/insights.md: "Spike: WebGL renderer vs SVG at 1k / 10k / 100k nodes;
layout in a worker; a decision". The proposal expected sigma.js on graphology (WebGL) for the
global graph and d3-force drawn as SVG for the local one, both marked **(verify)**. The decision
2026-11-28-insights-are-built-for-100-000-note-vaults-local-graph-first left the renderer to this
spike.

## Decision

- **Layout:** d3-force (ISC; 4 packages: d3-force, d3-quadtree, d3-dispatch, d3-timer; 55 KB
  unpacked, about 5.6 KB gzipped in a worker bundle) in a Web Worker of our own, positions streamed
  to the page. No layout on the UI thread.
- **Local graph (step 2):** drawn as SVG, one element per node and edge with attributes set
  through the DOM (no inline `style` markup), which also gives keyboard focus and accessible names
  for free.
- **Global graph (step 3):** drawn on a Canvas2D, with hit-testing through d3-quadtree; clustered
  above 2,000 notes (R-3.2.37), as decided on 2026-11-28 and confirmed here.
- **No WebGL renderer now.** sigma stays a candidate, to be measured again on hardware with a GPU
  before any adoption (sigma 3.0.2 measured better than 4.0.6 here and is a third of its size).
- **Nothing is added to `app/package.json` in this step:** d3-force comes in with the local graph
  (step 2), checked by `make app-licences` then.
- **No CSP change** for either renderer: both run under the desktop's CSP
  (`app/src-tauri/tauri.conf.json`), which is stricter than the web build's.

## The dependency (step 2, 2026-12-01)

- `d3-force` 3.0.1 (ISC, published 2026-11-03), pinned in `app/package.json` `dependencies`;
  `@types/d3-force` 3.0.10 (MIT) in `devDependencies`. Its own dependencies `d3-quadtree`,
  `d3-dispatch` and `d3-timer` 3.0.2 (ISC) were already in the lockfile through mermaid's `d3`, as
  was `d3-force` itself: the lockfile gains no package, the app imports it directly now.
  `make app-licences` passes (ISC is on deny.toml's list).
- The worker is `app/src/shell/insights/layout.worker.ts`, loaded with
  `new Worker(new URL(…, import.meta.url), { type: "module" })`, which Vite emits as its own file
  under `assets/`; the layout itself (`layout.ts`) is pure and seeded (`randomSource`), so the
  worker and the in-page fallback (a test DOM has no worker) give the same positions.
- The global graph's hit-testing scans its at most 2,000 nodes (clustered above) per pointer
  move instead of a d3-quadtree: microseconds at that size, and one dependency fewer to import.
  A quadtree comes back if the bound grows.

## Measurements

2026-12-01, AMD Ryzen 7 8845HS (16 threads), no GPU reachable (Chromium's WebGL is SwiftShader,
software; WebKit's reports a masked "Apple GPU" and is almost certainly software too, so every
WebGL number is a lower bound). Headless Chromium 159 and WebKit 27.2 through Playwright; pages
bundled with esbuild and served with the desktop CSP as a header; a seeded random graph with about
three edges per node and some hubs; d3-force until alpha 0.05 (131 ticks), ForceAtlas2 (Barnes-Hut)
up to 300 iterations; medians of 3 runs at 1k and 10k, one run at 100k. First frame in ms; frame
times p50/p95 in ms while positions stream in and while panning.

| renderer | browser | first frame 1k / 10k / 100k | streaming 10k | pan 10k / 100k |
|---|---|---|---|---|
| Canvas2D | Chromium | 21 / 82 / 692 | 16.7 / 16.8 | 17 / 17; 183 / 200 |
| Canvas2D | WebKit | 25 / 93 / 804 | 48 / 57 | 47 / 53; 377 / 417 |
| SVG | Chromium | 18 / 162 / 1,962 | 150 / 200 | 50 / 67; 483 / 567 |
| SVG | WebKit | 24 / 341 / 3,766 | 198 / 216 | 81 / 97; 846 |
| sigma 4.0.6 (WebGL) | Chromium | 245 / 821 / 7,110 | 417 / 433 | 383 / 400; 4,150 |
| sigma 4.0.6 (WebGL) | WebKit | 122 / 603 / 4,459 | 251 / 275 | 229 / 238; 2,163 |

- At 300 nodes (the local graph's size) SVG and Canvas draw their first frame in 8–20 ms and keep
  16–17 ms frames in both browsers.
- Layout in node (nothing else on the CPU): d3-force about 50 ms a tick at 10k and 1.1 s at 100k;
  ForceAtlas2 about 35 ms and 820 ms an iteration. Settling 100,000 nodes takes minutes, before any
  drawing: an unclustered 100k graph is not feasible with any renderer.
- JS heap at the end (Chromium): sigma 14 / 76 / 436 MB, Canvas 3 / 13 / 8 MB, SVG 9 / 3 / 59 MB.
- No CSP violation and no error in any run.

## Alternatives turned down

- **sigma 4 + graphology + graphology-layout-forceatlas2** (MIT; 6 packages; 116 KB gzipped, 23
  times d3's): slower than Canvas2D at every size on this (software-WebGL) machine; sigma 4 is
  young (4.0.0 on 2026-10-08, six patches by 4.0.6); graphology's last release is 2025-01 and the
  ForceAtlas2 package's 2024-11, each by one maintainer. Its ForceAtlas2 worker builds itself from
  a Blob URL, which the CSP refuses (`script-src 'self'`); our own worker importing
  `graphology-layout-forceatlas2/iterate.js` worked. Its `gestureTarget: "shared"` option adds an
  inline `<style>`, which `style-src 'self'` refuses. Its `fetch` and `createObjectURL` calls are
  only for image labels.
- **SVG for the global graph:** fine to a few thousand nodes, 2–4 s first frames and half-second
  frames at 100k.
- **Canvas2D for the local graph too:** fast, but focus, hover and screen-reader names would all be
  ours to build, which SVG's DOM gives.

## Tried and abandoned

- The ForceAtlas2 package's own worker supervisor (refused by the CSP, above).

## Where

docs/proposals/insights.md §3.1, §3.2, §4 and "Built"; R-3.2.37, R-3.2.40. The spike's pages and
raw results were kept outside the repository (a scratch folder of the session that ran it).
