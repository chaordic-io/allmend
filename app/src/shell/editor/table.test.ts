// R-3.6.65, R-3.6.66: a pipe table in the live view, drawn from the core's parse (R-3.1.69) as a
// grid off the cursor's lines, its source on them; a click in a cell puts the cursor in that
// cell's text; "Insert table" writes the skeleton.
import { EditorSelection, EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { liveEditor } from "../../test/liveEditor";
import { NO_HOOKS } from "../../test/previewHooks";
import { insertTable, TABLE_SKELETON } from "./formatting";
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

  it("shows the source on the cursor's lines", () => {
    const view = editor(TEXT, TEXT.indexOf("Cost"));
    expect(view.dom.querySelector(".cm-table")).toBeNull();
    expect(view.contentDOM.textContent).toContain("|:--|:-:|--:|");
  });

  it("puts the cursor in the clicked cell's text: at the character where the browser tells, else at its end", () => {
    const view = editor(TEXT);
    const cells = () => [...view.dom.querySelectorAll<HTMLElement>(".cm-table td")];
    const cost = cells()[2];
    cost?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(view.state.selection.main.head).toBe(TEXT.indexOf("3 \\| 4") + "3 \\| 4".length);
    expect(view.dom.querySelector(".cm-table")).toBeNull();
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
    expect(view.dom.querySelector(".cm-table")).toBeNull();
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

  it("draws the embed once while the grid is drawn, and cleans it up when the cursor moves onto the table", () => {
    const { log, hooks } = recording();
    const view = liveEditor(views, EMBED, EMBED.length, hooks);
    expect(view.dom.querySelector(".cm-table td .cm-embed button")).not.toBeNull();
    expect(log).toEqual(["mount a.png"]);
    view.dispatch({ selection: { anchor: EMBED.indexOf("x") } });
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

describe("R-3.6.66: Insert table", () => {
  const run = (doc: string, at: number) => {
    const state = EditorState.create({ doc, selection: EditorSelection.cursor(at) });
    const next = state.update(insertTable(state)).state;
    return { text: next.doc.toString(), head: next.selection.main.head };
  };

  it("writes the skeleton on lines of its own, the cursor in its first header cell", () => {
    expect(run("", 0)).toEqual({ text: TABLE_SKELETON, head: 2 });
    // On an empty line between paragraphs: blank lines keep both out of it.
    expect(run("one\n\ntwo", 4)).toEqual({ text: `one\n\n${TABLE_SKELETON}\n\ntwo`, head: 7 });
    expect(run("one\n\n\ntwo", 5).text).toBe(`one\n\n${TABLE_SKELETON}\n\ntwo`);
    // After a line of text, wherever the cursor is on it.
    expect(run("one\ntwo", 1)).toEqual({ text: `one\n\n${TABLE_SKELETON}\n\ntwo`, head: 7 });
    expect(run("one\n\ntwo", 8)).toEqual({ text: `one\n\ntwo\n\n${TABLE_SKELETON}`, head: 12 });
  });

  it("is a table the core reads, with two columns, a header row and one body row", () => {
    const text = run("Notes\n", 0).text;
    const table = coreParse("a.md", text).blocks?.find((b) => b.kind === "table")?.table;
    expect(table?.alignments).toEqual(["none", "none"]);
    expect(table?.rows.map((r) => r.cells.length)).toEqual([2, 2]);
    // The text before it stays a paragraph; the cursor is in the header's first cell.
    const { head } = run("Notes\n", 0);
    expect(table?.rows[0]?.cells[0]).toEqual({ start: head, end: head });
  });
});
