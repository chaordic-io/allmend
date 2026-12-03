// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, RankedHit, TaskId, TaskRow } from "../../core/types";
import { createDemoCore } from "../../test/demoData";
import { okResult, task, VAULT } from "../../test/fakeCore";
import { linkText, linkToOf, loadPickerRows, PICKER_NOTES, PICKER_TASKS, splitHeading, textRefused, writeLink, type PickerRow } from "./pickerRows";
import { parentOf } from "../notes/tree";

/** A ranked hit as the core gives it: a note's title, or a task's row. */
const ranked = (path: string, title: string, row: TaskRow | null = null): RankedHit => ({
  kind: row === null ? "note" : "task",
  vault: VAULT.id,
  path: path as NotePath,
  line: row?.line ?? 1,
  title,
  snippet: title,
  highlights: [],
  score: 1,
  task: row,
  page: null,
  more_pages: [],
});
const FROM = "projects/Website relaunch/Design notes.md" as NotePath;
const kinds = (rows: readonly PickerRow[]) => rows.map((r) => r.kind);

describe("R-3.6.98: the picker's rows", () => {
  it("ranks notes as the one search field does, in the note's vault, and lists projects by their index note", async () => {
    const core = createDemoCore();
    core.data.ranked["web"] = [ranked("Web notes.md", "Web notes"), ranked("projects/Website relaunch/index.md", "Website relaunch")];
    const rows = await loadPickerRows(core, VAULT.id, " web ", "en-US");
    // The same call the one field makes for notes (SearchOrCommand.tsx), at most 8, in the vault only.
    expect(core.searched[0]).toEqual({ scope: { kind: "vault", vault: VAULT.id }, request: { text: "web", kind: "notes", titles: true, limit: PICKER_NOTES, locale: "en-US" } });
    // A project's index note shows once, as the project.
    expect(rows.filter((r) => r.kind !== "create")).toEqual([
      { kind: "note", path: "Web notes.md", title: "Web notes" },
      { kind: "project", path: "projects/Website relaunch/index.md", title: "Website relaunch" },
    ]);
  });

  it("lists open tasks first, then done and cancelled ones, at most 5", async () => {
    const core = createDemoCore();
    const open = Array.from({ length: 3 }, (_, i) => task(`Plan ${String(i)}`));
    const closed = [task("Plan done", { status: "done" }), task("Plan dropped", { status: "cancelled" }), task("Plan old", { status: "done" })];
    core.data.ranked["plan"] = [...closed, ...open].map((row) => ranked(row.path, row.title, row));
    const rows = await loadPickerRows(core, VAULT.id, "plan", "en-US");
    const tasks = rows.flatMap((r) => (r.kind === "task" ? [`${r.title}:${r.status}`] : []));
    expect(tasks).toEqual(["Plan 0:open", "Plan 1:open", "Plan 2:open", "Plan done:done", "Plan dropped:cancelled"]);
    expect(tasks).toHaveLength(PICKER_TASKS);
    expect(core.searched.map((s) => s.request.status)).toEqual([undefined, "open", "done"]);
  });

  it("offers headings when the text has a #, of the notes its note part finds", async () => {
    const core = createDemoCore();
    core.data.ranked["Landing"] = [ranked("Landing page.md", "Landing page")];
    core.data.search = [
      { kind: "headings", vault: VAULT.id, path: "Landing page.md" as NotePath, label: "Hero section", insert: "Landing page#Hero section" },
      { kind: "headings", vault: VAULT.id, path: "Other.md" as NotePath, label: "Hero image", insert: "Other#Hero image" },
    ];
    const rows = await loadPickerRows(core, VAULT.id, "Landing#hero", "en-US");
    expect(rows.filter((r) => r.kind === "heading")).toEqual([{ kind: "heading", path: "Landing page.md", heading: "Hero section" }]);
    // No tasks and no new note for a heading: `#` can't be in a note's name for a link.
    expect(kinds(rows)).not.toContain("task");
    expect(kinds(rows)).not.toContain("create");
    expect(splitHeading("Note # Head ")).toEqual({ note: "Note", heading: "Head" });
    expect(splitHeading("Note")).toEqual({ note: "Note", heading: null });
  });

  it("ends with “Create note” when no note is called exactly what was typed, ignoring case and accents", async () => {
    const core = createDemoCore();
    core.data.ranked["Cafe plan"] = [ranked("Cafe planning.md", "Cafe planning")];
    expect((await loadPickerRows(core, VAULT.id, "Cafe plan", "en-US")).at(-1)).toEqual({ kind: "create", title: "Cafe plan" });
    core.data.ranked["café plan"] = [ranked("Cafe plan.md", "Cafe Plan")];
    expect(kinds(await loadPickerRows(core, VAULT.id, "café plan", "en-US"))).not.toContain("create");
    expect(kinds(await loadPickerRows(core, VAULT.id, "", "en-US"))).not.toContain("create");
  });

  it("offers only “Link to <address>” for a web address", async () => {
    const core = createDemoCore();
    expect(await loadPickerRows(core, VAULT.id, " https://example.com/a ", "en-US")).toEqual([{ kind: "web", address: "https://example.com/a" }]);
    expect(core.searched).toEqual([]);
  });

  it("lists the vault's first notes while nothing is typed", async () => {
    const core = createDemoCore();
    const rows = await loadPickerRows(core, VAULT.id, "", "en-US");
    expect(rows.flatMap((r) => (r.kind === "note" ? [r.title] : []))).toEqual(["Landing page", "Daily 25 Nov"]);
    expect(core.searched).toEqual([]);
  });
});

describe("R-3.6.98: what a picked row links to", () => {
  it("a task without an id gets one first (EnsureId); one with an id asks nothing", async () => {
    const core = createDemoCore();
    const at = { vault: VAULT.id, path: "Inbox.md" as NotePath, line: 3, id: null };
    core.result = () => okResult({ task: { ...at, id: "t-new1" as TaskId } });
    expect(await linkToOf(core, VAULT.id, FROM, { kind: "task", task: at, title: "Pay", status: "open" })).toEqual({ kind: "task", id: "t-new1" });
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "ensure_id", task: at }]);
    const before = core.applied.length;
    expect(await linkToOf(core, VAULT.id, FROM, { kind: "task", task: { ...at, id: "t-old1" as TaskId }, title: "Pay", status: "open" })).toEqual({ kind: "task", id: "t-old1" });
    expect(core.applied).toHaveLength(before);
  });

  it("“Create note” makes the note in the folder of the note being edited, then links it", async () => {
    const core = createDemoCore();
    expect(parentOf(FROM)).toBe("projects/Website relaunch");
    expect(parentOf("Inbox.md")).toBe("");
    const link = await writeLink(core, VAULT.id, FROM, { kind: "create", title: "Hero copy" }, "the copy", false);
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "create_note", folder: "projects/Website relaunch", name: "Hero copy" }]);
    expect(link).toBe("[[Hero copy|the copy]]");
  });

  it("links nothing when the note can't be made", async () => {
    const core = createDemoCore();
    core.failNext("applyOps", new CoreError("conflict"));
    await expect(linkToOf(core, VAULT.id, FROM, { kind: "create", title: "X" })).rejects.toMatchObject({ code: "conflict" });
  });

  it("a note, a project, a heading and a web address link as they are, no text in a table cell", async () => {
    const core = createDemoCore();
    const note = { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page" } as const;
    expect(await linkToOf(core, VAULT.id, FROM, note)).toEqual({ kind: "note", path: "Landing page.md" });
    expect(await linkToOf(core, VAULT.id, FROM, { kind: "project", path: "projects/Garden/index.md" as NotePath, title: "Garden" })).toEqual({ kind: "note", path: "projects/Garden/index.md" });
    expect(await linkToOf(core, VAULT.id, FROM, { kind: "heading", path: "Landing page.md" as NotePath, heading: "Hero" })).toEqual({ kind: "note", path: "Landing page.md", heading: "Hero" });
    expect(await writeLink(core, VAULT.id, FROM, { kind: "web", address: "https://example.com" }, "docs", false)).toBe("[docs](https://example.com)");
    expect(await writeLink(core, VAULT.id, FROM, note, "landing", true)).toBe("[[Landing page]]");
  });
});

describe("R-3.6.98: the selection as the link's text", () => {
  it("is none when blank", () => {
    expect(linkText("")).toBeNull();
    expect(linkText("  ")).toBeNull();
    expect(linkText(" the plan ")).toBe(" the plan ");
  });

  it("is refused, as the core refuses it, with [, ] or a line break", async () => {
    const core = createDemoCore();
    expect(await textRefused(core, VAULT.id, FROM, "see [this]")).toBe(true);
    expect(await textRefused(core, VAULT.id, FROM, "two\nlines")).toBe(true);
    expect(await textRefused(core, VAULT.id, FROM, "fine text")).toBe(false);
    expect(await textRefused(core, VAULT.id, FROM, null)).toBe(false);
    // A refusal about something else is not the text's.
    core.failNext("linkFor", new CoreError("invalid", "no link can name it"));
    expect(await textRefused(core, VAULT.id, FROM, "fine text")).toBe(false);
  });
});
