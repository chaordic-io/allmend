// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.12: the UI reaches vault content only through CoreApi and never parses markdown (E12).
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const MARKDOWN_LIBRARIES = /^(marked|markdown-it|remark.*|micromark.*|mdast.*|unified|commonmark|showdown|snarkdown|@codemirror\/lang-markdown|@lezer\/markdown|react-markdown)$/;
const src = import.meta.dirname;
const files = readdirSync(src, { withFileTypes: true, recursive: true })
  .filter((e) => e.isFile() && /\.tsx?$/.test(e.name) && !/\.test\.tsx?$/.test(e.name))
  .map((e) => join(e.parentPath, e.name));

describe("R-3.6.12: no markdown parsing in the UI", () => {
  it("depends on no markdown parser", () => {
    const pkg = JSON.parse(readFileSync(join(src, "..", "package.json"), "utf8")) as Record<string, Record<string, string> | undefined>;
    const deps = Object.keys({ ...pkg["dependencies"], ...pkg["devDependencies"] });
    expect(deps.filter((d) => MARKDOWN_LIBRARIES.test(d))).toEqual([]);
  });

  it("production code imports the fake core nowhere and reads no .md files", () => {
    for (const file of files.filter((f) => !f.startsWith(join(src, "test")))) {
      const code = readFileSync(file, "utf8");
      expect(code, file).not.toMatch(/from "[^"]*test\/fakeCore"/);
      expect(code, file).not.toMatch(/import [^;]*"[^"]*\.md(\?raw)?"/);
    }
  });
});
