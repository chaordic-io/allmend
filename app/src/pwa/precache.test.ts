// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.13: what the build keeps for offline use, and how it writes the list into the worker.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { PRECACHE_PLACEHOLDER, precacheFiles, SERVICE_WORKER_FILE, writePrecache } from "./precache";
import { SERVICE_WORKER_URL } from "./register";
import { readPrecache } from "./serviceWorker";

/** The string literal the worker's code passes on, read back as the worker reads it. */
function listIn(code: string) {
  const literal = /read\(("(?:[^"\\]|\\.)*")\)/.exec(code)?.[1];
  if (literal === undefined) throw new Error(`no list in ${code}`);
  return readPrecache(JSON.parse(literal) as string);
}

describe("R-3.12.13: the precache list", () => {
  it("keeps every file of the build but source maps and the worker, as sorted paths from the root", () => {
    expect(precacheFiles(["sw.js", "index.html", "assets/b.js", "assets/b.js.map", "assets/a.css", "pdfjs\\standard_fonts\\x.ttf", "/icon.svg", "sw.js.map", "assets/a.css"])).toEqual([
      "/assets/a.css",
      "/assets/b.js",
      "/icon.svg",
      "/index.html",
      "/pdfjs/standard_fonts/x.ttf",
    ]);
  });

  it("registers the worker at the file the build writes", () => {
    expect(SERVICE_WORKER_URL).toBe(`/${SERVICE_WORKER_FILE}`);
  });

  it("the worker's entry holds the placeholder the build replaces", () => {
    const entry = readFileSync(join(import.meta.dirname, "worker.ts"), "utf8");
    expect(entry).toContain(`"${PRECACHE_PLACEHOLDER}"`);
  });

  it("writes the list into the worker whatever quotes the minifier gave the placeholder", () => {
    for (const quote of ['"', "'", "`"]) {
      const code = `x();read(${quote}${PRECACHE_PLACEHOLDER}${quote});`;
      expect(listIn(writePrecache(code, { version: "v1", files: ["/index.html"] }))).toEqual({ version: "v1", files: ["/index.html"] });
    }
  });

  it("refuses a worker without the placeholder, or with it twice", () => {
    expect(() => writePrecache("read(1)", { version: "v", files: [] })).toThrow("0 times");
    expect(() => writePrecache(`a("${PRECACHE_PLACEHOLDER}");b("${PRECACHE_PLACEHOLDER}")`, { version: "v", files: [] })).toThrow("2 times");
  });

  it("the worker reads back exactly the list written, whatever the file names (property)", () => {
    // Replacement patterns (`$&`, `$1`) and quotes in a name are written as they are.
    fc.assert(
      fc.property(fc.string({ minLength: 1, maxLength: 12 }), fc.array(fc.string({ maxLength: 30 }).map((s) => `/${s}`)), (version, files) => {
        const code = `read("${PRECACHE_PLACEHOLDER}")`;
        expect(listIn(writePrecache(code, { version, files }))).toEqual({ version, files });
      }),
    );
  });
});
