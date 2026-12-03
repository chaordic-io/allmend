// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { afterEach, describe, expect, it } from "vitest";
import { present } from "../../test/render";
import type { FolderEntry, NotePath, VaultId } from "../../core/types";
import { canMove, fileStem, folderPaths, indexNote, joinPath, loadExpanded, parentOf, renameExpanded, saveExpanded, treeRows, withoutFolders } from "./tree";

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
    files: [],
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
    expect(rows.every((r) => r.kind !== "folder" || r.expanded)).toBe(true);
    // A folder whose name matches shows what is in it.
    expect(treeRows(demo, "", new Set(), "clients", "en-US").map((r) => r.name)).toEqual(["Work", "Clients", "Acme"]);
    expect(treeRows(demo, "", new Set(), "nothing like it", "en-US")).toEqual([]);
  });

  const segment = fc.constantFrom("a", "b", "Work", "Ä", "x y");
  const folderList = fc.array(fc.array(segment, { minLength: 1, maxLength: 3 }).map((s) => s.join("/")), { maxLength: 8 });

  it("opens a folder's index.md from its row instead of listing it, except at the tree's own top level (assumed 2026-11-27)", () => {
    const entries = listing(["Work", "Work/Clients"], { "": ["index", "Inbox"], Work: ["INDEX", "Plan"], "Work/Clients": ["Acme"] });
    const rows = treeRows(entries, "", new Set(["Work", "Work/Clients"]), "", "en-US");
    expect(rows.map((r) => r.name)).toEqual(["Work", "Clients", "Acme", "Plan", "index", "Inbox"]);
    expect(rows.find((r) => r.name === "Work")).toMatchObject({ index: "Work/INDEX.md" });
    expect(rows.find((r) => r.name === "Clients")).toMatchObject({ index: null });
    // A project's Notes tab starts at its folder: its index.md is a note there.
    expect(treeRows(entries, "Work", new Set(), "", "en-US").map((r) => r.name)).toEqual(["Clients", "INDEX", "Plan"]);
    // The filter does not find a folder by its hidden index.md's file name.
    expect(treeRows(entries, "Work", new Set(), "index", "en-US").map((r) => r.name)).toEqual(["INDEX"]);
    expect(treeRows(entries, "", new Set(), "index", "en-US").map((r) => r.name)).toEqual(["index"]);
  });

  it("finds a folder's index.md ignoring ASCII case, as the core does, and nothing else", () => {
    const [root] = listing([], { "": ["Index", "indexes", "index.md"] });
    expect(indexNote(present(root))).toBe("Index.md");
    const [none] = listing([], { "": ["indexes", "my index"] });
    expect(indexNote(present(none))).toBeNull();
  });

  it("draws every note of an all-open tree exactly once, each below its folder, a folder's index.md as the folder", () => {
    fc.assert(
      fc.property(folderList, fc.uniqueArray(fc.constantFrom("n1", "n2", "Ünd", "index"), { maxLength: 4 }), (folders, titles) => {
        const entries = listing(folders, Object.fromEntries(["", ...folders].map((f) => [f, titles])));
        const rows = treeRows(entries, "", new Set(entries.map((e) => e.path)), "", "en-US");
        const drawn = new Set(rows.map((r) => r.path));
        const notes = entries.flatMap((e) => e.notes.map((n) => n.path)).filter((p) => parentOf(p) === "" || fileStem(p) !== "index" || drawn.has(parentOf(p)));
        const asFolders = rows.flatMap((r) => (r.kind === "folder" && r.index !== null ? [r.index] : []));
        expect([...rows.filter((r) => r.kind === "note").map((r) => r.path), ...asFolders].sort()).toEqual([...notes].sort());
        for (const row of rows) if (row.kind === "folder" && row.index !== null) expect(parentOf(row.index)).toBe(row.path);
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
    const looped: FolderEntry[] = [{ vault, path: "", name: "", folders: ["a"], notes: [], files: [] }, { vault, path: "a", name: "a", folders: ["a", ""], notes: [], files: [] }];
    expect(treeRows(looped, "", new Set(["a", ""]), "", "en-US").map((r) => r.path)).toEqual(["a"]);
  });
});

describe("R-3.6.62: files in the notes tree", () => {
  const withFiles = (entries: FolderEntry[], files: Readonly<Record<string, readonly string[]>>): FolderEntry[] =>
    entries.map((e) => ({
      ...e,
      files: (files[e.path] ?? []).map((name) => ({ path: joinPath(e.path, name) as NotePath, name, kind: name.endsWith(".pdf") ? ("pdf" as const) : ("other" as const), size: name.length })),
    }));

  it("draws a folder's files among its notes by shown name, with their extension, kind and size", () => {
    const entries = withFiles(listing(["Work"], { "": ["Inbox", "Plan"], Work: ["Plan"] }), { "": ["agenda.pdf", "Plan.pdf", "zeta.csv"], Work: ["a.txt"] });
    const rows = treeRows(entries, "", new Set(["Work"]), "", "en-US");
    expect(rows.map((r) => `${r.kind}:${r.name}`)).toEqual(["folder:Work", "file:a.txt", "note:Plan", "file:agenda.pdf", "note:Inbox", "note:Plan", "file:Plan.pdf", "file:zeta.csv"]);
    const pdf = rows.find((r) => r.name === "agenda.pdf");
    expect(pdf).toMatchObject({ kind: "file", path: "agenda.pdf", fileKind: "pdf", size: 10, depth: 0, parent: null });
  });

  it("filters files by shown name, extension included, and opens the folders above a match", () => {
    const entries = withFiles(listing(["Work/Clients"], { Work: ["Plan"] }), { "Work/Clients": ["offer.pdf"] });
    const rows = treeRows(entries, "", new Set(), "OFFER pdf", "en-US");
    expect(rows.map((r) => r.path)).toEqual(["Work", "Work/Clients", "Work/Clients/offer.pdf"]);
  });

  it("moves a file like a note: anywhere but where it is", () => {
    expect(canMove("file", "Work/a.pdf", "Work")).toBe(false);
    expect(canMove("file", "Work/a.pdf", "")).toBe(true);
    expect(canMove("file", "Work/a.pdf", "Work/a.pdf")).toBe(true);
  });

  it("draws every note and file of an all-open tree exactly once, in order by shown name (property)", () => {
    const name = fc.stringMatching(/^[A-Za-z0-9 ]{1,6}$/);
    fc.assert(
      fc.property(fc.uniqueArray(name, { maxLength: 5 }), fc.uniqueArray(name, { maxLength: 5 }), (noteNames, fileNames) => {
        const sorted = (xs: readonly string[]) => [...xs].sort((a, b) => (a.toLowerCase() < b.toLowerCase() ? -1 : a.toLowerCase() > b.toLowerCase() ? 1 : 0));
        const entries = withFiles(listing([], { "": sorted(noteNames) }), { "": sorted(fileNames.map((f) => `${f}.pdf`)) });
        const rows = treeRows(entries, "", new Set(), "", "en-US");
        expect(rows.filter((r) => r.kind === "note").map((r) => r.name)).toEqual(sorted(noteNames));
        expect(rows.filter((r) => r.kind === "file").map((r) => r.name)).toEqual(sorted(fileNames.map((f) => `${f}.pdf`)));
        const shown = rows.map((r) => r.name.toLowerCase());
        expect(shown).toEqual([...shown].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0)));
      }),
    );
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

describe("R-3.6.60: the notes tree leaves out the closed project folders the Notes menu hides", () => {
  const projects = listing(["projects/Birthday", "projects/Birthday/Ideas", "projects/Trip", "Work"], { "projects/Birthday": ["index", "Guests"], "projects/Birthday/Ideas": ["Cake"], "projects/Trip": ["index"] });
  const paths = (entries: readonly FolderEntry[]) => entries.map((e) => e.path);

  it("R-3.6.60: hides a hidden project's folder with everything in it; plain folders stay", () => {
    const shown = withoutFolders(projects, new Set(["projects/Birthday"]));
    expect(paths(shown)).toEqual(["", "Work", "projects", "projects/Trip"]);
    expect(shown.find((e) => e.path === "projects")?.folders).toEqual(["projects/Trip"]);
    const rows = treeRows(shown, "", new Set(["projects"]), "", "en-US");
    expect(rows.map((r) => r.path)).toEqual(["Work", "projects", "projects/Trip"]);
    // A filter typed above the tree finds nothing in it either.
    expect(treeRows(shown, "", new Set(), "Cake", "en-US")).toEqual([]);
  });

  it("R-3.6.60: hides nothing without hidden folders, and never the tree's own root", () => {
    expect(withoutFolders(projects, new Set())).toEqual(projects);
    expect(paths(withoutFolders(projects, new Set(["projects/Birthday"]), "projects/Birthday"))).toContain("projects/Birthday");
  });

  it("R-3.6.60: leaves out exactly the folders inside a hidden one (property)", () => {
    fc.assert(
      fc.property(fc.subarray(paths(projects).filter((p) => p !== "")), (hidden) => {
        const shown = paths(withoutFolders(projects, new Set(hidden)));
        for (const path of paths(projects)) {
          const inside = hidden.some((h) => path === h || path.startsWith(`${h}/`));
          expect(shown.includes(path)).toBe(!inside);
        }
      }),
    );
  });
});
