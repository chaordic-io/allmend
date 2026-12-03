// SPDX-License-Identifier: AGPL-3.0-or-later
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { EXCEPTIONS, type Exception, allowList, allowed, problems } from "./licences";

// The app's folder. Under jsdom `URL` is jsdom's, which `fileURLToPath` does not take, so the
// path is made from this file's own.
const APP = resolve(fileURLToPath(import.meta.url), "../..");
const inApp = (f: string) => readFileSync(resolve(APP, f), "utf8");

const ALLOW = new Set(["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "MPL-2.0"]);

const lock = (packages: Record<string, object>) => JSON.stringify({ lockfileVersion: 3, packages: { "": { name: "app" }, ...packages } });

describe("allowList", () => {
  it("reads the allow list of deny.toml's [licenses] table, comments left out", () => {
    const toml = `[advisories]\nallow = ["X"]\n\n[licenses]\nversion = 2\nallow = [\n    "MIT", "ISC", # "GPL-3.0" in a comment\n    "MPL-2.0",\n]\nprivate = { ignore = true }\n\n[bans]\n`;
    expect([...allowList(toml)]).toEqual(["MIT", "ISC", "MPL-2.0"]);
    expect(() => allowList("[bans]\n")).toThrow(/allow list/);
  });

  it("reads the repository's deny.toml", () => {
    const allow = allowList(inApp("../deny.toml"));
    expect(allow.has("MIT")).toBe(true);
    expect(allow.has("GPL-3.0-or-later")).toBe(false);
  });
});

describe("allowed", () => {
  it.each([
    ["MIT", true],
    ["GPL-3.0-or-later", false],
    ["Apache-2.0 OR MIT", true],
    ["(MPL-2.0 OR Apache-2.0)", true],
    ["EPL-2.0 OR GPL-3.0-or-later", false],
    ["MIT AND GPL-3.0-or-later", false],
    ["MIT AND (GPL-2.0 OR Apache-2.0)", true],
    ["Apache-2.0 WITH LLVM-exception", true],
    ["MIT WITH LLVM-exception", false],
    ["", false],
    ["(MIT", false],
    ["MIT)", false],
    ["MIT OR", false],
    ["MIT WITH", false],
    ["OR MIT", false],
  ])("%s: %s", (expression, expected) => {
    expect(allowed(expression, ALLOW)).toBe(expected);
  });

  it("an OR is allowed when either side is, an AND when both are", () => {
    // An expression tree over allowed and other ids, against its truth value.
    type Tree = { id: string } | { op: "AND" | "OR"; l: Tree; r: Tree };
    const leaf = fc.constantFrom("MIT", "MPL-2.0", "GPL-3.0-or-later", "EPL-2.0").map((id): Tree => ({ id }));
    const { tree } = fc.letrec<{ tree: Tree }>((t) => ({
      tree: fc.oneof({ depthSize: "small", withCrossShrink: true }, leaf, fc.record({ op: fc.constantFrom<"AND" | "OR">("AND", "OR"), l: t("tree"), r: t("tree") })),
    }));
    const text = (n: Tree): string => ("id" in n ? n.id : `(${text(n.l)} ${n.op} ${text(n.r)})`);
    const value = (n: Tree): boolean => ("id" in n ? ALLOW.has(n.id) : n.op === "AND" ? value(n.l) && value(n.r) : value(n.l) || value(n.r));
    fc.assert(
      fc.property(tree, (n) => {
        expect(allowed(text(n), ALLOW)).toBe(value(n));
      }),
    );
  });
});

describe("problems", () => {
  const none = () => "";
  const elk: Exception = { path: "node_modules/elk", version: "1.0.0", licence: "GPL-3.0", reason: "stubbed", guard: { file: "vite.config.ts", contains: "elk-stub" } };

  it("passes allowed production packages and leaves dev-only and linked ones out", () => {
    const file = lock({
      "node_modules/a": { version: "1.0.0", license: "MIT" },
      "node_modules/tool": { version: "1.0.0", license: "GPL-3.0", dev: true },
      "node_modules/local": { link: true },
    });
    expect(problems(file, ALLOW, [], none)).toEqual([]);
  });

  it("fails a package with another licence, or none, that has no exception", () => {
    const file = lock({
      "node_modules/b": { version: "2.0.0", license: "GPL-3.0" },
      "node_modules/c": { version: "1.0.0" },
      "node_modules/d": { version: "1.0.0", license: "MIT", devOptional: true, optional: true },
      "node_modules/e": { version: "1.0.0", license: "LGPL-2.1", devOptional: true },
    });
    expect(problems(file, ALLOW, [], none)).toEqual([
      "node_modules/b@2.0.0 (GPL-3.0) is not on deny.toml's allow list and has no exception",
      "node_modules/c@1.0.0 (no licence given) is not on deny.toml's allow list and has no exception",
      "node_modules/e@1.0.0 (LGPL-2.1) is not on deny.toml's allow list and has no exception",
    ]);
  });

  it("accepts an exception only for its version and licence, and only while its guard holds", () => {
    const at = (version: string, license: string) => lock({ "node_modules/elk": { version, license } });
    expect(problems(at("1.0.0", "GPL-3.0"), ALLOW, [elk], () => "alias: elk-stub")).toEqual([]);
    expect(problems(at("1.0.0", "GPL-3.0"), ALLOW, [elk], () => "no alias")).toEqual([
      "node_modules/elk@1.0.0 (GPL-3.0): its exception needs vite.config.ts to contain elk-stub",
    ]);
    expect(problems(at("1.1.0", "GPL-3.0"), ALLOW, [elk], () => "elk-stub")).toHaveLength(1);
    expect(problems(at("1.0.0", "AGPL-3.0"), ALLOW, [elk], () => "elk-stub")).toHaveLength(1);
  });

  it("refuses a lockfile without packages", () => {
    expect(problems(JSON.stringify({ lockfileVersion: 1, dependencies: {} }), ALLOW, [], none)).toEqual([
      "the lockfile has no `packages` (lockfileVersion 2 or later)",
    ]);
  });

  it("the app's lockfile passes, and each guard holds in the app as it is", () => {
    const allow = allowList(inApp("../deny.toml"));
    expect(problems(inApp("package-lock.json"), allow, EXCEPTIONS, inApp)).toEqual([]);
    for (const e of EXCEPTIONS) if (e.guard !== undefined) expect(inApp(e.guard.file)).toContain(e.guard.contains);
  });
});

describe("the command", () => {
  const run = (...args: string[]) => spawnSync(process.execPath, [resolve(APP, "scripts/licences.ts"), ...args], { encoding: "utf8" });

  it("passes the app's lockfile, fails one with a package it does not allow, and needs its arguments", () => {
    expect(run(resolve(APP, "../deny.toml"), resolve(APP, "package-lock.json")).status).toBe(0);
    const dir = mkdtempSync(join(tmpdir(), "licences-"));
    const bad = join(dir, "package-lock.json");
    writeFileSync(bad, lock({ "node_modules/gpl": { version: "1.0.0", license: "GPL-3.0-only" } }));
    const failed = run(resolve(APP, "../deny.toml"), bad);
    expect(failed.status).toBe(1);
    expect(failed.stderr).toContain("node_modules/gpl@1.0.0 (GPL-3.0-only) is not on deny.toml's allow list");
    expect(run().status).toBe(2);
  });
});
