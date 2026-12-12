// SPDX-License-Identifier: AGPL-3.0-or-later
// The time budgets of the timing tests (`*.timing.test.ts`, here and in the app), the TypeScript
// twin of test_support::bench::within (crates/test-support/src/bench.rs). A time over its budget
// fails, unless ALLMEND_SCALE_BUDGETS is `report`: CI's gate sets that, since GitHub's shared
// runners are not the machine the budgets were set on (the WASM parse took 18.8 ms there against
// about 9 ms here, 2026-12-12), and the test's own checks of what it computed still run. The
// budgets are enforced in `make check` on the reference machine at every verified point
// (SPEC section 6; decisions 2026-12-08-ci-reports-the-scale-benchmarks-times-the-budgets-are-enforc
// and 2026-12-12-ci-reports-the-typescript-timing-tests-times-too).

/** The variable that makes {@link withinBudget} report a time over its budget instead of failing. */
export const BUDGETS = "ALLMEND_SCALE_BUDGETS";

/** The line printed for a time over its budget when only reported, as the Rust benchmarks print it. */
export const REPORTED = "perf: over budget (reported only)";

/**
 * {@link withinBudget}'s decision: `null` within the budget, the line to print when over it and
 * only reported. Throws over the budget when enforced (`mode` unset), and for any `mode` but
 * `report`, so a typo can't turn the check off.
 */
export function budgetVerdict(what: string, took: number, budget: number, mode: string | undefined, detail = ""): string | null {
  if (mode !== undefined && mode !== "report") throw new Error(`${BUDGETS} is \`${mode}\`: only \`report\` is known`);
  if (took < budget) return null;
  const message = `${what} took ${took.toFixed(2)} ms, budget ${String(budget)} ms${detail === "" ? "" : ` (${detail})`}`;
  if (mode === undefined) throw new Error(message);
  return `${REPORTED}: ${message}`;
}

/** Checks the time `took` (ms) of `what` against its `budget` (ms), as {@link budgetVerdict} decides; `detail` (the runs) goes into the message. */
export function withinBudget(what: string, took: number, budget: number, detail = ""): void {
  const line = budgetVerdict(what, took, budget, process.env[BUDGETS], detail);
  if (line !== null) process.stderr.write(`${line}\n`);
}
