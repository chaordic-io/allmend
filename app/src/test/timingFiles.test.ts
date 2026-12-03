// SPDX-License-Identifier: AGPL-3.0-or-later
// Timing tests skip themselves under coverage, and `make app-test` (for the app) and
// `make wasm-js-test` (for the WASM bridge, crates/vault-wasm/js/test) run every
// `*.timing.test.ts` again without it (src/test/timing.ts; decision
// 2026-11-30-timing-claims-are-measured-without-coverage-instrumentation). A test that skips under
// coverage in a file not named so would never run in the gate, so every file that uses
// UNDER_COVERAGE must be named so.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const src = join(import.meta.dirname, "..");
const wasmTests = join(src, "..", "..", "crates", "vault-wasm", "js", "test");

/** The files under `dir` that use UNDER_COVERAGE, but for the helper and this guard. */
function using(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true, recursive: true })
    .filter((e) => e.isFile() && /\.tsx?$/.test(e.name) && e.name !== "timing.ts" && e.name !== "timingFiles.test.ts")
    .map((e) => join(e.parentPath, e.name))
    .filter((file) => readFileSync(file, "utf8").includes("UNDER_COVERAGE"));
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
