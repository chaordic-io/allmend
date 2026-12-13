// SPDX-License-Identifier: AGPL-3.0-or-later
// Timing claims under coverage: v8's precise coverage counts every block it runs, third-party
// code included, so a timing taken under it measures the instrumentation (KaTeX drew 500 formulas
// in 100–139 ms under coverage, about 40 ms without). A test of such a claim skips itself under
// coverage, in a file named `*.timing.test.ts`; `make app-timing` runs every such file again without
// (timingFiles.test.ts fails on a file that uses this flag but is not named so).
export const UNDER_COVERAGE = process.env["ALLMEND_COVERAGE"] === "1";

// A time over its budget fails, unless CI's gate asks only to report it (the WASM bridge's
// budget.ts, shared with its timing tests; decision 2026-12-12-ci-reports-the-typescript-timing-tests-times-too).
export { withinBudget } from "@vault-wasm/js/test/budget";

/**
 * The time a timing claim is judged by: the best of its runs. The work timed is the same each
 * run, and a busy machine only ever adds to it (another process on the core, a collection by the
 * engine), never takes from it, so the fastest run is the one nearest what the code itself costs.
 * A median still moved with the load: LocalGraph's layout took 1.9 s against 200 ms in a gate run
 * while other jobs ran (2026-12-03), about 120 ms on its own (R-3.6.154; decision
 * 2026-12-04-timing-claims-take-the-best-run-and-run-alone).
 */
export function best(times: readonly number[]): number {
  return times.length === 0 ? Infinity : Math.min(...times);
}
