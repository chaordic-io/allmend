// SPDX-License-Identifier: AGPL-3.0-or-later
import katex from "katex";
import { describe, expect, it } from "vitest";
import { best, UNDER_COVERAGE } from "../../test/timing";
import { drawMath } from "./math";

function draw(tex: string, display: boolean): void {
  drawMath(katex, document.createElement("span"), tex, `$${tex}$`, display, (reason) => reason);
}

describe("R-3.6.102: formulas drawn by KaTeX, timed", () => {
  // R-3.6.102 (notes-round §3.6, verified here): KaTeX draws 500 formulas, every fifth a display
  // sum, in under 100 ms (about 40 ms in this test DOM, after a warm-up); the editor draws only
  // the formulas in view, and each again only when its source changes. The best of 5 decides
  // (src/test/timing.ts `best`: a busy machine only ever adds time).
  // Timed without coverage only (src/test/timing.ts): `make app-test` runs every *.timing.test.ts again so.
  it.skipIf(UNDER_COVERAGE)("draws 500 formulas within 100 ms", () => {
    const formula = (i: number) => (i % 5 === 0 ? `\\sum_{k=0}^{${String(i)}} k^2` : `x_{${String(i)}}^2 + \\frac{a}{b}`);
    for (let i = 0; i < 50; i += 1) draw(formula(i), i % 5 === 0);
    const times: number[] = [];
    for (let run = 0; run < 5; run += 1) {
      const started = performance.now();
      for (let i = 0; i < 500; i += 1) draw(formula(i), i % 5 === 0);
      times.push(performance.now() - started);
    }
    const fastest = best(times);
    expect(fastest, `best ${fastest.toFixed(1)} ms of ${times.map((t) => t.toFixed(1)).join(", ")}`).toBeLessThan(100);
  });
});
