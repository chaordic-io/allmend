// SPDX-License-Identifier: AGPL-3.0-or-later
// Timing tests skip themselves under coverage, and `make app-test` (for the app) and
// `make wasm-js-test` (for the WASM bridge, crates/vault-wasm/js/test) run every
// `*.timing.test.ts` again without it (src/test/timing.ts; decision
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
  return timing && !text.includes("withinBudget(") ? [`${file}: no withinBudget`, ...bare] : bare;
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

  it("flags a bare time bound outside the timing tests unless it says it is no budget", () => {
    const bare = "const took = performance.now() - start;\nexpect(took).toBeLessThan(500);\n";
    expect(bareTimeBounds(bare, false)).toEqual([2]);
    expect(bareTimeBounds(`// Not a budget: a complexity guard.\n${bare.split("\n")[1] ?? ""}`, false)).toEqual([]);
    expect(bareTimeBounds(`// Not a budget: a complexity guard.\n${bare.split("\n")[1] ?? ""}`, true)).toEqual([2]);
    expect(bareTimeBounds("expect(best(times)).toBeLessThan(16);", true)).toEqual([1]);
    expect(bareTimeBounds("expect(next).toBeLessThan(count);", false)).toEqual([]);
  });
});
