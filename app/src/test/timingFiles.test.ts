// SPDX-License-Identifier: AGPL-3.0-or-later
// Timing tests skip themselves under coverage, and `make app-timing` (for the app) and
// `make wasm-timing` (for the WASM bridge, crates/vault-wasm/js/test) run every
// `*.timing.test.ts` again without it, in the gate's timed pass, one at a time with nothing else
// running (decision 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone) (src/test/timing.ts; decision
// 2026-11-30-timing-claims-are-measured-without-coverage-instrumentation). A test that skips under
// coverage in a file not named so would never run in the gate, so every file that uses
// UNDER_COVERAGE must be named so. And every timing test checks its times through withinBudget, which
// CI's gate only reports (decision 2026-12-12-ci-reports-the-typescript-timing-tests-times-too): a
// bare `expect(time).toBeLessThan(...)` would be enforced on GitHub's shared runners and fail at
// random. A time bound outside the timing files that is no budget (a complexity guard with a wide
// margin) says so in a `Not a budget` comment on the line before.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const src = join(import.meta.dirname, "..");
const wasmTests = join(src, "..", "..", "crates", "vault-wasm", "js", "test");

/** The TypeScript files under `dir`, but for the helper and this guard. */
function sources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true, recursive: true })
    .filter((e) => e.isFile() && /\.tsx?$/.test(e.name) && e.name !== "timing.ts" && e.name !== "timingFiles.test.ts")
    .map((e) => join(e.parentPath, e.name));
}

/** The files under `dir` that use UNDER_COVERAGE. */
function using(dir: string): string[] {
  return sources(dir).filter((file) => readFileSync(file, "utf8").includes("UNDER_COVERAGE"));
}

const BOUND = /\.toBeLessThan(OrEqual)?\(/;
const TIME = /performance\.now|Date\.now|\btook\b|\bbest\(|\bmedian\b|\bfastest\b|\btimes\b/;

/**
 * The lines (1-based) of `text` that bound a time with a bare `toBeLessThan`: in a timing test
 * every one, elsewhere those without a `Not a budget` comment on the line before.
 */
function bareTimeBounds(text: string, timing: boolean): number[] {
  const lines = text.split("\n");
  return lines.flatMap((line, i) => {
    if (!BOUND.test(line) || !TIME.test(line)) return [];
    return timing || !(lines[i - 1] ?? "").includes("Not a budget") ? [i + 1] : [];
  });
}

/** What is wrong with the test file `text` (`timing` when named `*.timing.test.ts`), as `file: why`. */
function budgetProblems(file: string, text: string): string[] {
  const timing = file.endsWith(".timing.test.ts");
  const bare = bareTimeBounds(text, timing).map((line) => `${file}:${String(line)}: a bare time bound`);
  // A budget outside a timing file would run under coverage, beside the gate's other steps
  // (mathPreview.test.ts's 16 ms took 17.98 ms there, 2026-12-13); the helper's own test is the one exception.
  const astray = !timing && !file.endsWith("budget.test.ts") && text.includes("withinBudget(") ? [`${file}: withinBudget outside a *.timing.test.ts`] : [];
  if (timing && !text.includes("withinBudget(")) return [`${file}: no withinBudget`, ...bare];
  return [...astray, ...bare];
}

describe("timing tests run without coverage", () => {
  it.each([
    ["the app", src],
    ["the WASM bridge", wasmTests],
  ])("in %s, every file that uses UNDER_COVERAGE is a *.timing.test.ts, which the gate runs again", (_, dir) => {
    const files = using(dir);
    expect(files.length).toBeGreaterThan(0);
    expect(files.filter((file) => !file.endsWith(".timing.test.ts"))).toEqual([]);
  });
});

describe("timing tests check their times through withinBudget", () => {
  it.each([
    ["the app", src],
    ["the WASM bridge", wasmTests],
  ])("in %s, every timing test calls withinBudget and no test bounds a time bare", (_, dir) => {
    const tests = sources(dir).filter((file) => /\.test\.tsx?$/.test(file));
    expect(tests.filter((file) => file.endsWith(".timing.test.ts")).length).toBeGreaterThan(0);
    expect(tests.flatMap((file) => budgetProblems(file, readFileSync(file, "utf8")))).toEqual([]);
  });

  // The guard catches the bypass: each timing test, with its withinBudget line put back to the bare
  // bound it replaced, fails it.
  it("catches a timing test that goes back to a bare bound", () => {
    const timingTests = [src, wasmTests].flatMap(sources).filter((file) => file.endsWith(".timing.test.ts"));
    expect(timingTests.length).toBeGreaterThan(0);
    for (const file of timingTests) {
      const text = readFileSync(file, "utf8");
      const bare = text.replace(/withinBudget\(([^,]+), ([^,]+), ([^,)]+)[^;]*;/g, "expect($2).toBeLessThan($3);");
      expect(bare, file).not.toBe(text);
      expect(budgetProblems(file, bare), file).toContain(`${file}: no withinBudget`);
      expect(bareTimeBounds(bare, true).length, file).toBeGreaterThan(0);
    }
  });

  it("flags a budget in a file the coverage run times beside the gate's other steps", () => {
    const text = 'withinBudget("a note", took, 16);\n';
    expect(budgetProblems("src/a.test.ts", text)).toEqual(["src/a.test.ts: withinBudget outside a *.timing.test.ts"]);
    expect(budgetProblems("src/a.timing.test.ts", text)).toEqual([]);
  });

  it("flags a bare time bound outside the timing tests unless it says it is no budget", () => {
    const bare = "const took = performance.now() - start;\nexpect(took).toBeLessThan(500);\n";
    expect(bareTimeBounds(bare, false)).toEqual([2]);
    expect(bareTimeBounds(`// Not a budget: a complexity guard.\n${bare.split("\n")[1] ?? ""}`, false)).toEqual([]);
    expect(bareTimeBounds(`// Not a budget: a complexity guard.\n${bare.split("\n")[1] ?? ""}`, true)).toEqual([2]);
    expect(bareTimeBounds("expect(best(times)).toBeLessThan(16);", true)).toEqual([1]);
    expect(bareTimeBounds("expect(next).toBeLessThan(count);", false)).toEqual([]);
  });
});

describe("the gate measures time only in its timed pass", () => {
  // Decision 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone: the first pass
  // runs its steps side by side, so a timing taken there measures the other steps (wasm.timing.test.ts
  // went over its budget beside the coverage run, 2026-12-13).
  const makefile = readFileSync(join(src, "..", "..", "Makefile"), "utf8");
  const prerequisites = (target: string): string[] => ((new RegExp(`^${target}:(.*)$`, "m").exec(makefile))?.[1] ?? "").trim().split(/\s+/);
  const recipe = (target: string): string => (new RegExp(`^${target}:.*\n((?:\t.*\n|#.*\n)*)`, "m").exec(makefile))?.[1] ?? "";

  it("runs every timing pass and the scale benchmarks in the timed pass, after the side by side one", () => {
    expect(prerequisites("check-timed")).toEqual(expect.arrayContaining(["scale", "app-timing", "wasm-timing"]));
    expect(recipe("check")).toMatch(/check-parallel\n.*check-timed/);
    for (const timed of ["scale", "app-timing", "wasm-timing"]) expect(prerequisites("check-parallel")).not.toContain(timed);
  });

  it("keeps the timing runs out of the targets the first pass runs", () => {
    for (const target of prerequisites("check-parallel")) expect(recipe(target), target).not.toMatch(/\.timing\.test\.|--ignored/);
    expect(recipe("app-timing")).toMatch(/\.timing\.test\. --no-file-parallelism/);
    expect(recipe("wasm-timing")).toMatch(/\.timing\.test\. --no-file-parallelism/);
  });

  // The web journeys that time frames (TIMED in playwright.config.ts) run in a pass of their own;
  // both passes read TIMED, so none drops out of both when one is added to it.
  it("runs the web journeys that time frames from TIMED alone, after the others, naming none by hand", () => {
    const config = readFileSync(join(src, "test", "e2e", "playwright.config.ts"), "utf8");
    const timed = [...((/export const TIMED = \[([^\]]*)\]/.exec(config))?.[1] ?? "").matchAll(/"([^"]+)"/g)].map((m) => m[1] ?? "");
    expect(timed.length).toBeGreaterThan(0);
    for (const file of timed) expect(readdirSync(join(src, "test", "e2e")), file).toContain(file);
    expect(config).toMatch(/E2E_UNTIMED"\] === "1" \? \{ testIgnore: TIMED \}/);
    expect(config).toMatch(/E2E_TIMED"\] === "1" \? \{ testMatch: TIMED \}/);
    const web = recipe("app-e2e-web");
    expect(web).toMatch(/E2E_UNTIMED=1 .*\n.*E2E_TIMED=1 .*--workers=1 /);
    expect(web).not.toMatch(/\w\.e2e\.ts/);
  });
});
