// Timing tests skip themselves under coverage and `make app-test` runs every `*.timing.test.ts`
// again without it (src/test/timing.ts). A test that skips under coverage in a file not named so
// would never run in the gate, so every file that uses UNDER_COVERAGE must be named so.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const src = join(import.meta.dirname, "..");

describe("timing tests run without coverage", () => {
  it("every file that uses UNDER_COVERAGE is a *.timing.test.ts, which `make app-test` runs again", () => {
    const using = readdirSync(src, { withFileTypes: true, recursive: true })
      .filter((e) => e.isFile() && /\.tsx?$/.test(e.name) && e.name !== "timing.ts" && e.name !== "timingFiles.test.ts")
      .map((e) => join(e.parentPath, e.name))
      .filter((file) => readFileSync(file, "utf8").includes("UNDER_COVERAGE"));
    expect(using.length).toBeGreaterThan(0);
    expect(using.filter((file) => !file.endsWith(".timing.test.ts"))).toEqual([]);
  });
});
