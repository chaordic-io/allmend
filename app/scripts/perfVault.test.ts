// SPDX-License-Identifier: AGPL-3.0-or-later
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { DEFAULT_OPTIONS, generatePerfVault, writePerfVault } from "./perfVault.ts";

const small = { ...DEFAULT_OPTIONS, notes: 120, tasks: 400, longNotes: 1 };
const TASK = /^\s*- \[[ xX-]\] /;

describe("the performance pass's large vault", () => {
  it("is the same for the same seed, and another for another seed", () => {
    expect([...generatePerfVault(small)]).toEqual([...generatePerfVault(small)]);
    expect([...generatePerfVault({ ...small, seed: 2 })]).not.toEqual([...generatePerfVault(small)]);
  });

  it("has the notes and at least the tasks asked for, and long notes of 2,000 lines", () => {
    const files = generatePerfVault(small);
    const notes = [...files.keys()].filter((p) => p.endsWith(".md"));
    // The notes asked for, plus the inbox, three views, the tables note and five conflicted notes.
    expect(notes.length).toBe(small.notes + 10);
    const projectTasks = [...files].filter(([p]) => !p.startsWith("Reference/")).flatMap(([, text]) => text.split("\n").filter((l) => TASK.test(l)));
    expect(projectTasks.length).toBeGreaterThanOrEqual(small.tasks);
    const long = files.get("Reference/Long documents/Long reference document 1.md") ?? "";
    expect(long.split("\n").length).toBe(2001);
  });

  it("has unique task ids of the format's shape, and links only to notes that exist", () => {
    const files = generatePerfVault(small);
    const ids = [...files.values()].flatMap((text) => [...text.matchAll(/@id\(([^)]+)\)/g)].map((m) => m[1] ?? ""));
    expect(new Set(ids).size).toBe(ids.length);
    for (const id of ids) expect(id).toMatch(/^t-[a-z2-7]{4,8}$/);
    const titles = new Set([...files.keys()].filter((p) => p.endsWith(".md")).map((p) => p.split("/").pop()?.replace(/\.md$/, "")));
    const targets = [...files.values()].flatMap((text) => [...text.matchAll(/\[\[([^\]|#]+)/g)].map((m) => m[1] ?? ""));
    expect(targets.length).toBeGreaterThan(0);
    for (const target of targets) expect(titles.has(target)).toBe(true);
  });

  it("has only portable paths, none differing only in case", () => {
    const paths = [...generatePerfVault(DEFAULT_OPTIONS).keys()];
    for (const path of paths) {
      expect(path).not.toMatch(/[\\:*?"<>|]/);
      for (const part of path.split("/")) expect(part).not.toMatch(/[. ]$/);
    }
    expect(new Set(paths.map((p) => p.toLowerCase())).size).toBe(paths.length);
  });

  it("writes its files into an empty folder, and refuses one that is not", () => {
    const root = mkdtempSync(join(tmpdir(), "perf-vault-test-"));
    try {
      const folder = join(root, "vault");
      const count = writePerfVault(folder, small);
      const written = readdirSync(folder, { recursive: true, withFileTypes: true }).filter((e) => e.isFile());
      expect(written.length).toBe(count);
      expect(readFileSync(join(folder, "Inbox.md"), "utf8")).toContain("# Inbox");
      expect(() => writePerfVault(folder, small)).toThrow(/not empty/);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});
