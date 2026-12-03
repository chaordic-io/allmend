// SPDX-License-Identifier: AGPL-3.0-or-later
// Timing claims under coverage: v8's precise coverage counts every block it runs, third-party
// code included, so a timing taken under it measures the instrumentation (KaTeX drew 500 formulas
// in 100–139 ms under coverage, about 40 ms without). A test of such a claim skips itself under
// coverage, in a file named `*.timing.test.ts`; `make app-test` runs every such file again without
// (timingFiles.test.ts fails on a file that uses this flag but is not named so).
export const UNDER_COVERAGE = process.env["ALLMEND_COVERAGE"] === "1";
