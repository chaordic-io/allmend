// SPDX-License-Identifier: AGPL-3.0-or-later
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["test/**/*.test.ts"],
    // Whether this run is under coverage: the frame-budget timings skip themselves then, and
    // `make wasm-js-test` runs them again without (decision
    // 2026-11-30-timing-claims-are-measured-without-coverage-instrumentation).
    env: { ALLMEND_COVERAGE: process.argv.includes("--coverage") ? "1" : "" },
    coverage: { provider: "v8", include: ["src/**"], thresholds: { lines: 90 } },
  },
});
