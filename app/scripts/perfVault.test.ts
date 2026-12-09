// SPDX-License-Identifier: AGPL-3.0-or-later
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { textPdf } from "../src/test/fixtures/pdfs.ts";
import { DEFAULT_MULTI_OPTIONS, DEFAULT_OPTIONS, generateMultiVault, generatePerfVault, MULTI_VAULT_NAMES, parseArgs, writeMultiVault, writePerfVault } from "./perfVault.ts";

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

const smallMulti = { ...DEFAULT_MULTI_OPTIONS, vaults: 3, notes: 80, tasks: 200, longNotes: 1, pdfs: 2 };
const ids = (files: ReadonlyMap<string, string | Uint8Array>) =>
  [...files.values()].filter((v): v is string => typeof v === "string").flatMap((text) => [...text.matchAll(/@id\(([^)]+)\)/g)].map((m) => m[1] ?? ""));

describe("several large vaults opened together", () => {
  it("keeps the single vault's default shape: the same files as before the multi-vault option", () => {
    // idBase 0 is the single vault's own numbering.
    expect([...generatePerfVault({ ...small, idBase: 0 })]).toEqual([...generatePerfVault(small)]);
  });

  it("is the same for the same options, each vault from its own seed and under its own name", () => {
    const a = generateMultiVault(smallMulti, textPdf);
    expect(a.map((v) => [v.name, [...v.files]])).toEqual(generateMultiVault(smallMulti, textPdf).map((v) => [v.name, [...v.files]]));
    expect(a.map((v) => v.name)).toEqual(MULTI_VAULT_NAMES.slice(0, 3));
    expect(a[0]?.files.get("Inbox.md")).toBe(a[1]?.files.get("Inbox.md"));
    const notesOf = (i: number) => [...(a[i]?.files.keys() ?? [])].filter((p) => p.endsWith(".md")).sort();
    expect(notesOf(0)).not.toEqual(notesOf(1));
    expect(generateMultiVault({ ...smallMulti, vaults: 7 }).map((v) => v.name).slice(5)).toEqual(["Vault 6", "Vault 7"]);
  });

  it("has task ids distinct across all its vaults, each of the format's shape", () => {
    const all = generateMultiVault(smallMulti).flatMap((v) => ids(v.files));
    expect(all.length).toBeGreaterThan(300);
    expect(new Set(all).size).toBe(all.length);
    for (const id of all) expect(id).toMatch(/^t-[a-z2-7]{4,8}$/);
  });

  it("puts the PDFs asked for in each vault, readable text PDFs, and none with no maker of PDFs", () => {
    expect([...(generateMultiVault(smallMulti)[0]?.files.keys() ?? [])].some((p) => p.endsWith(".pdf"))).toBe(false);
    for (const vault of generateMultiVault(smallMulti, textPdf)) {
      const pdfs = [...vault.files].filter(([p]) => p.endsWith(".pdf"));
      expect(pdfs.length).toBe(smallMulti.pdfs);
      for (const [path, bytes] of pdfs) {
        expect(path).toMatch(new RegExp(`^Documents/${vault.name} document \\d+\\.pdf$`));
        const text = new TextDecoder().decode(bytes as Uint8Array);
        expect(text.startsWith("%PDF-")).toBe(true);
        expect(text).toContain(`(${vault.name} document`);
      }
    }
  });

  it("writes each vault into its own folder, and refuses a folder that is not empty", () => {
    const root = mkdtempSync(join(tmpdir(), "perf-multi-test-"));
    try {
      const folder = join(root, "vaults");
      const roots = writeMultiVault(folder, smallMulti, textPdf);
      expect(roots).toEqual(MULTI_VAULT_NAMES.slice(0, 3).map((n) => join(folder, n)));
      for (const vault of roots) expect(readFileSync(join(vault, "Inbox.md"), "utf8")).toContain("# Inbox");
      expect(readFileSync(join(roots[0] ?? "", "Documents", "Work document 1.pdf")).subarray(0, 5).toString()).toBe("%PDF-");
      expect(() => writeMultiVault(folder, smallMulti)).toThrow(/not empty/);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("reads one vault or, with --vaults, several from the command line", () => {
    expect(parseArgs(["out"])).toEqual({ folder: "out", options: DEFAULT_OPTIONS });
    expect(parseArgs(["out", "--notes", "10", "--seed", "4"])).toEqual({ folder: "out", options: { ...DEFAULT_OPTIONS, notes: 10, seed: 4 } });
    expect(parseArgs(["out", "--vaults", "3", "--pdfs", "1"])).toEqual({ folder: "out", multi: { ...DEFAULT_MULTI_OPTIONS, vaults: 3, pdfs: 1 } });
    expect(() => parseArgs(["out", "--pdfs", "1"])).toThrow(/several vaults/);
    expect(() => parseArgs(["out", "--bogus", "1"])).toThrow(/unknown option/);
    expect(() => parseArgs([])).toThrow(/usage/);
  });
});
