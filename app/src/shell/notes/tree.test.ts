import fc from "fast-check";
import { afterEach, describe, expect, it } from "vitest";
import type { FolderEntry, NotePath, VaultId } from "../../core/types";
import { canMove, fileStem, folderPaths, joinPath, loadExpanded, parentOf, renameExpanded, saveExpanded, treeRows } from "./tree";

const vault = "v" as VaultId;

/** A listing as the core gives it: every folder of `paths` (and their parents), with notes. */
function listing(folders: readonly string[], notes: Readonly<Record<string, readonly string[]>> = {}): FolderEntry[] {
  const all = new Set([""]);
  for (const f of folders) for (let p = f; p !== ""; p = parentOf(p)) all.add(p);
  const sorted = [...all].sort();
  return sorted.map((path) => ({
    vault,
    path,
    name: path.slice(path.lastIndexOf("/") + 1),
    folders: sorted.filter((c) => c !== "" && c !== path && parentOf(c) === path),
    notes: (notes[path] ?? []).map((title) => ({ vault, path: joinPath(path, `${title}.md`) as NotePath, title })),
  }));
}

const demo = listing(["Work", "Work/Clients", "daily"], { "": ["Inbox", "Landing page"], Work: ["Plan"], "Work/Clients": ["Acme"], daily: ["2026-11-25"] });

afterEach(() => {
  window.localStorage.clear();
});

describe("R-3.6.41: the notes tree's rows", () => {
  it("shows folders first, then notes, each in the core's order, and a folder's content only when it is open", () => {
    expect(treeRows(demo, "", new Set(), "", "en-US").map((r) => [r.kind, r.name, r.depth])).toEqual([
      ["folder", "Work", 0],
      ["folder", "daily", 0],
      ["note", "Inbox", 0],
      ["note", "Landing page", 0],
    ]);
    const open = treeRows(demo, "", new Set(["Work"]), "", "en-US");
    expect(open.map((r) => r.name)).toEqual(["Work", "Clients", "Plan", "daily", "Inbox", "Landing page"]);
    expect(open.find((r) => r.name === "Plan")).toMatchObject({ depth: 1, parent: "Work" });
    expect(open.find((r) => r.name === "Work")).toMatchObject({ expanded: true });
  });

  it("starts at a project's folder for its Notes tab", () => {
    expect(treeRows(demo, "Work", new Set(), "", "en-US").map((r) => r.name)).toEqual(["Clients", "Plan"]);
  });

  it("filters by every word, ignoring case and accents, and opens the folders above a match", () => {
    const rows = treeRows(demo, "", new Set(), "acmé", "en-US");
    expect(rows.map((r) => r.name)).toEqual(["Work", "Clients", "Acme"]);
    expect(rows.every((r) => r.kind === "note" || r.expanded)).toBe(true);
    // A folder whose name matches shows what is in it.
    expect(treeRows(demo, "", new Set(), "clients", "en-US").map((r) => r.name)).toEqual(["Work", "Clients", "Acme"]);
    expect(treeRows(demo, "", new Set(), "nothing like it", "en-US")).toEqual([]);
  });

  const segment = fc.constantFrom("a", "b", "Work", "Ä", "x y");
  const folderList = fc.array(fc.array(segment, { minLength: 1, maxLength: 3 }).map((s) => s.join("/")), { maxLength: 8 });

  it("draws every note of an all-open tree exactly once, each below its folder", () => {
    fc.assert(
      fc.property(folderList, fc.uniqueArray(fc.constantFrom("n1", "n2", "Ünd"), { maxLength: 3 }), (folders, titles) => {
        const entries = listing(folders, Object.fromEntries(["", ...folders].map((f) => [f, titles])));
        const rows = treeRows(entries, "", new Set(entries.map((e) => e.path)), "", "en-US");
        const notes = entries.flatMap((e) => e.notes.map((n) => n.path));
        expect(rows.filter((r) => r.kind === "note").map((r) => r.path).sort()).toEqual([...notes].sort());
        expect(new Set(rows.map((r) => `${r.kind}:${r.path}`)).size).toBe(rows.length);
        rows.forEach((row, i) => {
          if (row.parent === null) expect(row.depth).toBe(0);
          else expect(rows.findIndex((r) => r.kind === "folder" && r.path === row.parent)).toBeLessThan(i);
        });
      }),
    );
  });

  it("with a filter, draws only matches and the folders above them", () => {
    fc.assert(
      fc.property(folderList, fc.constantFrom("n1", "ünd", "b"), (folders, filter) => {
        const entries = listing(folders, Object.fromEntries(["", ...folders].map((f) => [f, ["n1", "Ünd"]])));
        const rows = treeRows(entries, "", new Set(), filter, "en-US");
        const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
        for (const row of rows) {
          const inMatchingFolder = row.kind === "note" && fold(fileStem(parentOf(row.path))).includes(fold(filter));
          if (row.kind === "note") expect(fold(row.name).includes(fold(filter)) || inMatchingFolder).toBe(true);
          else expect(rows.some((r) => r.parent === row.path) || fold(row.name).includes(fold(filter))).toBe(true);
        }
      }),
    );
  });

  it("draws a folder the listing has below itself only once", () => {
    const looped: FolderEntry[] = [{ vault, path: "", name: "", folders: ["a"], notes: [] }, { vault, path: "a", name: "a", folders: ["a", ""], notes: [] }];
    expect(treeRows(looped, "", new Set(["a", ""]), "", "en-US").map((r) => r.path)).toEqual(["a"]);
  });
});

describe("paths, moves and the open folders", () => {
  it("names paths", () => {
    expect(parentOf("a/b/c.md")).toBe("a/b");
    expect(parentOf("c.md")).toBe("");
    expect(joinPath("", "x")).toBe("x");
    expect(joinPath("a", "x")).toBe("a/x");
    expect(fileStem("a/Plan.MD")).toBe("Plan");
    expect(fileStem("a/Folder")).toBe("Folder");
    expect(folderPaths(demo)).toEqual(["", "Work", "Work/Clients", "daily"]);
  });

  it("refuses a move to where it already is, or of a folder into itself", () => {
    expect(canMove("note", "Work/Plan.md", "Work")).toBe(false);
    expect(canMove("note", "Work/Plan.md", "")).toBe(true);
    expect(canMove("folder", "Work", "Work/Clients")).toBe(false);
    expect(canMove("folder", "Work", "Work")).toBe(false);
    expect(canMove("folder", "Work/Clients", "")).toBe(true);
    expect(canMove("folder", "Work", "Workshop")).toBe(true);
  });

  it("remembers the open folders per tree on this device, and starts closed when it can't", () => {
    saveExpanded("v|", new Set(["b", "a"]));
    expect(loadExpanded("v|")).toEqual(new Set(["a", "b"]));
    expect(loadExpanded("v|Work")).toEqual(new Set());
    window.localStorage.setItem("notes-tree-open:bad", "{not json");
    expect(loadExpanded("bad")).toEqual(new Set());
    window.localStorage.setItem("notes-tree-open:odd", JSON.stringify(["a", 3]));
    expect(loadExpanded("odd")).toEqual(new Set(["a"]));
  });

  it("keeps the folders below a renamed one open under its new path", () => {
    expect(renameExpanded(new Set(["Work", "Work/Clients", "Workshop", "daily"]), "Work", "Job")).toEqual(new Set(["Job", "Job/Clients", "Workshop", "daily"]));
    fc.assert(
      fc.property(fc.array(fc.constantFrom("a", "a/b", "ab", "c", "a/b/c")), (open) => {
        const there = renameExpanded(new Set(open), "a", "z");
        expect(renameExpanded(there, "z", "a")).toEqual(new Set(open));
      }),
    );
  });
});
