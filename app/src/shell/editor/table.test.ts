// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.65, R-3.6.66: a pipe table in the live view, drawn from the core's parse (R-3.1.69) as a
// grid wherever the cursor is (docs/proposals/visual-tables.md §3.2: it was drawn only off the
// cursor's lines, its source on them; editing in place is ./tableGrid.test.ts); a click in a
// read-only grid puts the cursor in that cell's text; "Insert table" places the core's table.
import { EditorSelection, EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { liveEditor } from "../../test/liveEditor";
import { NO_HOOKS } from "../../test/previewHooks";
import { placeTable } from "./formatting";
import { cellOffset, decorate, type LivePreviewHooks } from "./livePreview";
import { buildSpecs, type DecoSpec } from "./specs";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
});

/** An editor with the cursor at `cursor` (the end), re-parsed by the core on every change. */
const editor = (text: string, cursor = text.length) => liveEditor(views, text, cursor);

const tableSpec = (text: string) => {
  const spec = buildSpecs(coreParse("a.md", text), text).find((s): s is Extract<DecoSpec, { type: "table" }> => s.type === "table");
  if (spec === undefined) throw new Error("no table");
  return spec;
};

const TEXT = "Intro\n\n| Name | **Due** | Cost |\n|:--|:-:|--:|\n| Café [[Plan]] | `a\\|b` | 3 \\| 4 |\n| - [ ] not a task |\n\nafter";

describe("R-3.6.65: tables in the live view", () => {
  it("makes a grid spec from the core's parse: alignments, rows, each cell's text and markup", () => {
    const spec = tableSpec(TEXT);
    expect(TEXT.slice(spec.from, spec.to)).toBe("| Name | **Due** | Cost |\n|:--|:-:|--:|\n| Café [[Plan]] | `a\\|b` | 3 \\| 4 |\n| - [ ] not a task |");
    expect(spec.alignments).toEqual(["left", "center", "right"]);
    const texts = spec.rows.map((row) => row.map((cell) => cell.parts.map((p) => (p.kind === "text" ? p.text : `<${p.kind}>`)).join("")));
    // Delimiters and a cell's `\|` backslash are hidden; a missing cell is empty; a link is a chip
    // part (R-3.6.96; decision 2026-11-30-linking-is-made-friendlier-…; it was its raw text).
    expect(texts).toEqual([
      ["Name", "Due", "Cost"],
      ["Café <link>", "a|b", "3 | 4"],
      ["- [ ] not a task", "", ""],
    ]);
    const due = spec.rows[0]?.[1]?.parts[0];
    expect(due?.kind === "text" ? due.classes : []).toContain("cm-strong");
    const link = spec.rows[1]?.[0]?.parts.find((p) => p.kind === "link");
    expect(link?.kind === "link" ? [link.link.target, link.from] : []).toEqual(["Plan", TEXT.indexOf("[[Plan]]") - spec.from]);
    // Offsets count from the table's start, so a cell's range is its text.
    const cost = spec.rows[1]?.[2];
    expect(cost === undefined ? "" : TEXT.slice(spec.from + cost.from, spec.from + cost.to)).toBe("3 \\| 4");
    // No checkbox: a table holds no task (R-3.1.69).
    expect(buildSpecs(coreParse("a.md", TEXT), TEXT).some((s) => s.type === "checkbox")).toBe(false);
  });

  it("draws a real table off the cursor's lines, aligned, its markup drawn and its syntax hidden", () => {
    const view = editor(TEXT);
    const table = view.dom.querySelector(".cm-table table");
    expect(table).not.toBeNull();
    const heads = [...(table?.querySelectorAll("thead th") ?? [])];
    expect(heads.map((th) => th.textContent)).toEqual(["Name", "Due", "Cost"]);
    expect(heads.every((th) => th.getAttribute("scope") === "col")).toBe(true);
    expect(heads.map((th) => (th as HTMLElement).style.textAlign)).toEqual(["left", "center", "right"]);
    expect(table?.querySelector("thead .cm-strong")?.textContent).toBe("Due");
    const rows = [...(table?.querySelectorAll("tbody tr") ?? [])].map((tr) => [...tr.querySelectorAll("td")].map((td) => td.textContent));
    // The link is the same chip as in the text (R-3.6.96): its target as written until its state comes.
    expect(rows).toEqual([
      ["Café Plan", "a|b", "3 | 4"],
      ["- [ ] not a task", "", ""],
    ]);
    expect(table?.querySelector("td .cm-link-chip")?.getAttribute("data-target")).toBe("Plan");
    expect([...(table?.querySelectorAll("td .cm-inline-code") ?? [])].map((c) => c.textContent).join("")).toBe("a|b");
    // The pipes are not shown as text.
    expect(view.contentDOM.textContent).not.toContain("|:--|");
  });

  it("stays a grid with the cursor on its lines (§3.2; its source shows only in Source mode or \"Edit as text\")", () => {
    const view = editor(TEXT, TEXT.indexOf("Cost"));
    expect(view.dom.querySelector(".cm-table")).not.toBeNull();
    expect(view.contentDOM.textContent).not.toContain("|:--|:-:|--:|");
  });

  it("puts the cursor in the clicked cell's text: at the character where the browser tells, else at its end", () => {
    const view = editor(TEXT);
    const cells = () => [...view.dom.querySelectorAll<HTMLElement>(".cm-table td")];
    const cost = cells()[2];
    cost?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(view.state.selection.main.head).toBe(TEXT.indexOf("3 \\| 4") + "3 \\| 4".length);
    // The grid stays drawn (§3.2).
    expect(view.dom.querySelector(".cm-table")).not.toBeNull();
    // With the caret's position known: the character in the text part clicked.
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    const cafe = cells()[0]?.querySelector("[data-part]");
    const node = cafe?.firstChild;
    const doc = document as { caretPositionFromPoint?: unknown };
    doc.caretPositionFromPoint = () => ({ offsetNode: node, offset: 2 });
    try {
      cafe?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    } finally {
      delete doc.caretPositionFromPoint;
    }
    expect(view.state.selection.main.head).toBe(TEXT.indexOf("Café") + 2);
  });

  it("maps a click to the cell's text, never past it", () => {
    const cell = { from: 10, to: 14, parts: [{ kind: "text" as const, text: "ab", classes: [], from: 10 }, { kind: "text" as const, text: "cd", classes: [], from: 12 }] };
    expect(cellOffset(cell, 1, 1)).toBe(13);
    expect(cellOffset(cell, 0, 99)).toBe(12);
    expect(cellOffset(cell, null, 0)).toBe(14);
    expect(cellOffset({ from: 3, to: 3, parts: [] }, null, 0)).toBe(3);
  });

  it("draws the grid even where a cell's syntax starts at the table's first character", () => {
    const text = "**a** | b\n--|--\nc | d\n\nx";
    const state = EditorState.create({ doc: text, selection: EditorSelection.cursor(text.length) });
    const decorations = decorate(state, buildSpecs(coreParse("a.md", text), text), false, NO_HOOKS);
    const replaced: number[] = [];
    decorations.between(0, text.length, (from, to, deco) => {
      if ((deco.spec as { block?: boolean }).block === true) replaced.push(from, to);
    });
    expect(replaced).toEqual([0, text.indexOf("\n\n")]);
  });

  it("draws a table at the end of the text without a line break", () => {
    const view = editor("| a | b |\n|---|---|\n| c | d |", 0);
    view.dispatch({ selection: { anchor: 0 } });
    expect([...view.dom.querySelectorAll(".cm-table td")].map((td) => td.textContent)).toEqual(["c", "d"]);
    view.dispatch({ changes: { from: 0, insert: "x\n\n" }, selection: { anchor: 0 } });
    expect([...view.dom.querySelectorAll(".cm-table td")].map((td) => td.textContent)).toEqual(["c", "d"]);
  });
});

describe("R-3.6.65: an embed in a drawn table cell", () => {
  const EMBED = "| Pic | Note |\n|--|--|\n| ![[a.png]] | x |\n\nafter";
  /** Hooks whose embed draws a button and records each mount and cleanup. */
  const recording = () => {
    const log: string[] = [];
    const hooks: LivePreviewHooks = {
      ...NO_HOOKS,
      renderEmbed: (container, link) => {
        log.push(`mount ${link.target}`);
        const button = document.createElement("button");
        button.textContent = "Open";
        container.append(button);
        return () => log.push(`cleanup ${link.target}`);
      },
    };
    return { log, hooks };
  };

  it("draws the embed once while the grid is drawn, keeps it as the cursor moves onto the table, and cleans it up when the table goes", () => {
    const { log, hooks } = recording();
    const view = liveEditor(views, EMBED, EMBED.length, hooks);
    expect(view.dom.querySelector(".cm-table td .cm-embed button")).not.toBeNull();
    expect(log).toEqual(["mount a.png"]);
    view.dispatch({ selection: { anchor: EMBED.indexOf("x") } });
    expect(view.dom.querySelector(".cm-table")).not.toBeNull();
    expect(log).toEqual(["mount a.png"]);
    // Typing in another cell draws that cell again, not the embed's.
    view.dispatch({ changes: { from: EMBED.indexOf("x") + 1, insert: "y" } });
    expect(log).toEqual(["mount a.png"]);
    view.dispatch({ changes: { from: 0, to: EMBED.indexOf("after") } });
    expect(view.dom.querySelector(".cm-table")).toBeNull();
    expect(log).toEqual(["mount a.png", "cleanup a.png"]);
  });

  it("cleans the embed up when the view goes", () => {
    const { log, hooks } = recording();
    const view = liveEditor(views, EMBED, EMBED.length, hooks);
    views.splice(views.indexOf(view), 1);
    view.destroy();
    expect(log).toEqual(["mount a.png", "cleanup a.png"]);
  });

  it("leaves a click on the embed's own control to it; a click elsewhere on the embed goes to the end of the cell", () => {
    const { hooks } = recording();
    const view = liveEditor(views, EMBED, EMBED.length, hooks);
    const button = view.dom.querySelector(".cm-table .cm-embed button");
    expect(button?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }))).toBe(true);
    expect(view.state.selection.main.head).toBe(EMBED.length);
    expect(view.dom.querySelector(".cm-table")).not.toBeNull();
    // docs/decisions/2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts.md
    view.dom.querySelector(".cm-table .cm-embed")?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(view.state.selection.main.head).toBe(EMBED.indexOf("![[a.png]]") + "![[a.png]]".length);
  });

  it("opens a cell's link on Ctrl/Cmd-click through the hook, the cursor staying where it was", () => {
    const opened: string[] = [];
    const view = liveEditor(views, TEXT, TEXT.length, { ...NO_HOOKS, onOpenLink: (link) => opened.push(link.target) });
    for (const key of ["ctrlKey", "metaKey"] as const) {
      view.dom.querySelector(".cm-table .cm-link")?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, [key]: true }));
    }
    expect(opened).toEqual(["Plan", "Plan"]);
    expect(view.state.selection.main.head).toBe(TEXT.length);
    expect(view.dom.querySelector(".cm-table")).not.toBeNull();
  });
});

describe("R-3.6.66: where Insert table puts the core's table", () => {
  const TABLE = "|     |     |\n| --- | --- |\n|     |     |";
  const run = (doc: string, from: number, to = from, replace = false) => {
    const state = EditorState.create({ doc, selection: EditorSelection.single(from, to) });
    const spec = placeTable(state, TABLE, replace);
    const next = state.update(spec).state;
    return { text: next.doc.toString(), at: spec.tableFrom };
  };

  it("puts the table on lines of its own, blank lines keeping the text around out of it", () => {
    expect(run("", 0)).toEqual({ text: TABLE, at: 0 });
    // On an empty line between paragraphs: blank lines keep both out of it.
    expect(run("one\n\ntwo", 4)).toEqual({ text: `one\n\n${TABLE}\n\ntwo`, at: 5 });
    expect(run("one\n\n\ntwo", 5).text).toBe(`one\n\n${TABLE}\n\ntwo`);
    // After a line of text, wherever the cursor is on it.
    expect(run("one\ntwo", 1)).toEqual({ text: `one\n\n${TABLE}\n\ntwo`, at: 5 });
    expect(run("one\n\ntwo", 8)).toEqual({ text: `one\n\ntwo\n\n${TABLE}`, at: 10 });
  });

  it("keeps selected text, going after its last line, unless the table is made of it", () => {
    expect(run("one\ntwo", 0, 3).text).toBe(`one\n\n${TABLE}\n\ntwo`);
    expect(run("a\tb\nc\td\n\nx", 0, 7, true)).toEqual({ text: `${TABLE}\n\nx`, at: 0 });
  });

  it("replaces only the selection: text before and after it on its lines stays, on lines of its own", () => {
    expect(run("Budget: TBD", 8, 11, true)).toEqual({ text: `Budget: \n\n${TABLE}`, at: 10 });
    expect(run("Intro: a\tb\nc\td tail\nmore", 7, 14, true).text).toBe(`Intro: \n\n${TABLE}\n\n tail\nmore`);
    // A selection ending at the next line's start keeps that line.
    expect(run("a\tb\nc\td\nnext", 0, 8, true).text).toBe(`${TABLE}\n\nnext`);
    // With nothing selected, the cursor's line stays whole: the table goes after it.
    expect(run("one two", 3, 3, true).text).toBe(`one two\n\n${TABLE}`);
  });

  it("in a table, goes after its last line, the table whole and nothing in it replaced", () => {
    const doc = "| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\nafter";
    const inTable = { to: doc.indexOf("\nafter") };
    const state = EditorState.create({ doc, selection: EditorSelection.single(12, 14) });
    const spec = placeTable(state, TABLE, true, inTable);
    expect(state.update(spec).state.doc.toString()).toBe(`| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\n\n${TABLE}\n\nafter`);
  });

  it("is a table the core reads where it says, the text before it a paragraph", () => {
    const { text, at } = run("Notes\n", 0);
    const block = coreParse("a.md", text).blocks?.find((b) => b.kind === "table");
    expect(block?.span.start).toBe(at);
    expect(block?.table?.rows.map((r) => r.cells.length)).toEqual([2, 2]);
  });
});
