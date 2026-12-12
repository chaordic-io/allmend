// SPDX-License-Identifier: AGPL-3.0-or-later
// The frame budgets of the built WASM package in Node (R-3.6.49, R-3.6.102). Timing tests skip
// themselves under coverage, and `make wasm-js-test` runs every `*.timing.test.ts` again without
// it (decision 2026-11-30-timing-claims-are-measured-without-coverage-instrumentation;
// app/src/test/timingFiles.test.ts keeps every such test in a file named so). Needs
// `crates/vault-wasm/pkg/`, as test/wasm.test.ts does.
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { beforeAll, describe, expect, it } from "vitest";
import { withinBudget } from "./budget";

/** Whether this run is under coverage (vitest.config.ts). */
const UNDER_COVERAGE = process.env["ALLMEND_COVERAGE"] === "1";

const pkg = fileURLToPath(new URL("../../pkg/", import.meta.url));
type Wasm = typeof import("../../pkg/vault_wasm.js");
let wasm: Wasm;

beforeAll(async () => {
  if (!existsSync(`${pkg}vault_wasm_bg.wasm`)) {
    throw new Error(`build the package first: ${pkg} is missing (see docs/SPEC.md 3.12)`);
  }
  wasm = (await import("../../pkg/vault_wasm.js")) as Wasm;
  wasm.initSync({ module: readFileSync(`${pkg}vault_wasm_bg.wasm`) });
});

describe("vault-wasm frame budgets", () => {
  // R-3.6.49: the editor re-parses on every edit, so the core's parse of a large note (2,000
  // lines of headings, tasks with tokens, links, tags and styles), with its crossing into
  // JavaScript, fits in one frame (16 ms). Measured on the release WASM build this test drives
  // (`make wasm`: the wasm-release profile, as shipped). Not flaky: after a warm-up, the median of
  // 15 runs is compared, so one slow run (a GC pause) does not decide it, and the note takes about
  // 9 ms here (opt-level 3, Cargo.toml `wasm-release`), well under the bound. GitHub's shared
  // runners took 18.8 ms (2026-12-12), so CI's gate only reports a time over it (budget.ts).
  // v8's coverage instruments the glue that carries the parse into JavaScript, so under coverage
  // these timings measure the instrumentation (16.0 ms against about 12 without): they skip
  // themselves there, and `make wasm-js-test` runs them again without coverage.
  /** Runs `parse` 3 times to warm up, then 15 times: the median must fit `budget` (one frame, 16 ms). */
  const withinFrame = (what: string, parse: () => void, budget = 16) => {
    for (let i = 0; i < 3; i += 1) parse();
    const times: number[] = [];
    for (let i = 0; i < 15; i += 1) {
      const started = performance.now();
      parse();
      times.push(performance.now() - started);
    }
    times.sort((a, b) => a - b);
    const median = times[7] ?? Infinity;
    // Over the budget fails, unless CI's gate asks only to report it (budget.ts).
    withinBudget(`${what} (median of 15)`, median, budget, times.map((t) => t.toFixed(1)).join(", "));
  };
  it.skipIf(UNDER_COVERAGE)("parses a 2,000-line note within one frame (R-3.6.49)", () => {
    const lines: string[] = [];
    for (let i = 0; lines.length < 2000; i += 1) {
      if (i % 25 === 0) lines.push(`## Section ${String(i)}`, "");
      lines.push(`- [ ] Task ${String(i)} with **bold** and [[Note ${String(i % 40)}]] #tag${String(i % 9)} @due(2026-12-${String((i % 28) + 1).padStart(2, "0")}) @p(${["high", "medium", "low"][i % 3] ?? "low"})`);
      lines.push(`  - plain item with *emphasis*, \`code\` and a [link](https://example.com/${String(i)})`);
      if (i % 10 === 0) lines.push("> a quote with ~~struck~~ text", "");
    }
    const text = `# Big note\n\n${lines.join("\n")}\n`;
    withinFrame("parsing a 2,000-line note", () => {
      const parsed = wasm.parseNote("Big.md", text) as { tasks: unknown[] };
      expect(parsed.tasks.length).toBeGreaterThan(600);
    });
    // R-3.10.52: the editor asks for the procedure check after each parse; a note that is no
    // procedure is told from its frontmatter, so the parse and the check together fit the frame.
    withinFrame("parsing and checking a 2,000-line note", () => {
      wasm.parseNote("Big.md", text);
      expect(wasm.procedureCheck("Big.md", text)).toBeNull();
    });
    // A 2,000-line procedure's check (its own parse, read and lint) fits a frame of its own.
    const procedure = `---\ntype: procedure\ninputs: [client]\n---\n${text}`;
    withinFrame("checking a 2,000-line procedure", () => {
      const check = wasm.procedureCheck("Big.md", procedure) as { steps: number };
      expect(check.steps).toBeGreaterThan(600);
    });
  });
  // R-3.6.102, R-3.1.73: formulas keep the parse in its frame. A 2,000-line note with 500
  // formulas (every fifth display math) and prose with prices, parsed with its crossing into
  // JavaScript, stays within R-3.6.49's 16 ms; median of 15 after a warm-up, as above. On macOS
  // the budget is 18 ms (product owner 2026-12-11: a Mac is slower than the Linux desktop the
  // budgets were set on; an M1 Max measured 16.1 to 16.5 ms; decision
  // 2026-12-11-the-formula-parse-budget-is-18-ms-on-macos).
  const FORMULA_BUDGET_MS = process.platform === "darwin" ? 18 : 16;
  it.skipIf(UNDER_COVERAGE)("parses a 2,000-line note with 500 formulas within one frame (R-3.6.102)", () => {
    const lines: string[] = [];
    for (let i = 0; lines.length < 2000; i += 1) {
      if (i % 25 === 0) lines.push(`## Section ${String(i)}`, "");
      if (i < 500) lines.push(i % 5 === 0 ? `$$\\sum_{k=0}^{${String(i)}} k^2$$` : `- [ ] Task ${String(i)} with $x_{${String(i)}}^2$, costs $5 and [[Note ${String(i % 40)}]] #tag`);
      else lines.push(`- [ ] Task ${String(i)} with **bold** and [[Note ${String(i % 40)}]] #tag${String(i % 9)} @due(2026-12-01)`);
    }
    const text = `# Big note\n\n${lines.join("\n")}\n`;
    withinFrame("parsing a 2,000-line note with 500 formulas", () => {
      const parsed = wasm.parseNote("Math.md", text) as { math: unknown[] };
      expect(parsed.math).toHaveLength(500);
    }, FORMULA_BUDGET_MS);
  });
});
