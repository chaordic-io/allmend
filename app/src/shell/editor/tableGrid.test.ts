// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.65 (docs/proposals/visual-tables.md §3.2–§3.9): a pipe table edited in place as a grid,
// through the real core's parse and table ops (R-3.1.69): the cell's own editor, its keys, the
// grid's keys while navigating, the handles and menus, paste, undo, "Edit as text", the palette's
// commands and the ARIA grid.
import { history, undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import type { MenuItem } from "../Menu";
import type { Command } from "../commands";
import { CoreError } from "../../core/errors";
import { coreEditTable, coreNewTable, coreParse } from "../../test/coreParse";
import { liveEditor } from "../../test/liveEditor";
import { NO_HOOKS } from "../../test/previewHooks";
import type { LivePreviewHooks } from "./livePreview";
import { setRaw } from "./previewState";
import { cellAtPos, cellInput, focusEditor, insertTable, pasteAsTable, tableActive, tableAt, tablesOf, type TableHooks } from "./tableGrid";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
  document.body.replaceChildren();
});

/** The table the core reads in the text: its column and row counts. */
const tableSize = (text: string) => {
  const table = coreParse("a.md", text).blocks?.find((b) => b.kind === "table")?.table;
  return { columns: table?.alignments.length, rows: table?.rows.length };
};

/** Lets the microtasks and the core's answers settle. */
const settle = async () => {
  for (let i = 0; i < 6; i += 1) await new Promise((resolve) => setTimeout(resolve, 0));
};

interface Recorded {
  readonly menus: { label: string; items: readonly MenuItem[]; onClose: (refocus: boolean) => void }[];
  readonly said: string[];
  readonly formats: string[];
  readonly copied: string[];
  commands: readonly Command[] | null;
  readonly reported: unknown[];
}

/** An editor whose tables are edited in place, with hooks that record what the grid asks of the app. */
function grid(text: string, cursor = text.length, overrides: Partial<TableHooks> = {}) {
  const log: Recorded = { menus: [], said: [], formats: [], copied: [], commands: null, reported: [] };
  const table: TableHooks = {
    say: (key, values) => (values === undefined ? key : `${key} ${JSON.stringify(values)}`),
    edit: (t, line, op) => Promise.resolve(coreEditTable(t, line, op)),
    newTable: (columns, rows) => Promise.resolve(coreNewTable(columns, rows)),
    openMenu: (_anchor, label, items, onClose) => {
      log.menus.push({ label, items, onClose });
    },
    announce: (said) => {
      log.said.push(said);
    },
    format: (_view, key) => {
      log.formats.push(key);
    },
    copy: (copied) => {
      log.copied.push(copied);
    },
    noteTitle: () => "Plan",
    onCommands: (_view, commands) => {
      log.commands = commands;
    },
    report: (raw) => {
      log.reported.push(raw);
    },
    ...overrides,
  };
  const hooks: LivePreviewHooks = { ...NO_HOOKS, table };
  const view = liveEditor(views, text, cursor, hooks, history());
  const cells = () => [...view.dom.querySelectorAll<HTMLElement>(".cm-table td, .cm-table th")];
  const cell = (row: number, col: number) => view.dom.querySelector<HTMLElement>(`.cm-table [data-row="${String(row)}"][data-cell="${String(col)}"]`);
  /** The cell's own editor, if one is open. */
  const editor = () => {
    const dom = view.dom.querySelector<HTMLElement>(".cm-table__cell-editor");
    return dom === null ? null : EditorView.findFromDOM(dom);
  };
  const click = (row: number, col: number, init: MouseEventInit = {}) => {
    cell(row, col)?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, ...init }));
  };
  const key = (target: Element | null | undefined, key: string, init: KeyboardEventInit = {}) => {
    target?.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
  };
  /** Presses a key in the cell's editor. */
  const press = (k: string, init: KeyboardEventInit = {}) => {
    key(editor()?.contentDOM, k, init);
  };
  /** Types into the cell's editor at its caret, as typing does. */
  const type = (text: string) => {
    const e = editor();
    if (e === null) throw new Error("no cell editor");
    for (const ch of text) {
      const { from, to } = e.state.selection.main;
      // Through the input handlers, as the browser's input does.
      const handled = e.state.facet(EditorView.inputHandler).some((h) => h(e, from, to, ch, () => e.state.update({ changes: { from, to, insert: ch } })));
      if (!handled) e.dispatch({ changes: { from, to, insert: ch }, selection: { anchor: from + ch.length }, userEvent: "input.type" });
    }
  };
  const doc = () => view.state.doc.toString();
  const button = (cls: string, row = 0, col = 0) => (cls === "cm-table__corner" || cls === "cm-table__add-row" || cls === "cm-table__add-column" ? view.dom.querySelector<HTMLElement>(`.${cls}`) : cell(row, col)?.querySelector<HTMLElement>(`.${cls}`));
  return { view, log, cells, cell, editor, click, key, press, type, doc, button };
}

const TABLE = "Intro\n\n| Name | Cost |\n| ---- | ---- |\n| Tea  | 3    |\n| Cake | 5    |\n\nafter";

describe("R-3.6.65: the grid", () => {
  it("is a WAI-ARIA grid named for its note, its cells labelled by row and column", () => {
    const { view, cell } = grid(TABLE);
    const table = view.dom.querySelector(".cm-table__grid");
    expect(table?.getAttribute("role")).toBe("grid");
    expect(table?.getAttribute("aria-label")).toBe('table.gridLabel {"n":1,"title":"Plan"}');
    expect([table?.getAttribute("aria-rowcount"), table?.getAttribute("aria-colcount")]).toEqual(["3", "2"]);
    expect(cell(0, 1)?.getAttribute("role")).toBe("columnheader");
    expect(cell(2, 1)?.getAttribute("role")).toBe("gridcell");
    expect(cell(2, 1)?.getAttribute("aria-label")).toBe('table.cellLabel {"row":3,"rows":3,"column":"Cost"}');
    // One cell is in the tab order (roving), the first until another is focused.
    expect([...view.dom.querySelectorAll(".cm-table [tabindex='0']")].map((el) => el.textContent)).toEqual(["Name", "", ""]);
  });

  it("names an empty header's column by its number", () => {
    const { cell } = grid("|  | b |\n|--|--|\n| x | y |\n");
    expect(cell(1, 0)?.getAttribute("aria-label")).toBe('table.cellLabel {"row":2,"rows":2,"column":"table.column {\\"n\\":1}"}');
  });

  it("finds the cell at a position", () => {
    const { view } = grid(TABLE);
    const [table] = tablesOf(view.state);
    expect(table === undefined ? null : cellAtPos(table, TABLE.indexOf("Cake") + 2)).toEqual({ row: 2, col: 0 });
    expect(table === undefined ? null : cellAtPos(table, TABLE.indexOf("----"))).toBeNull();
  });
});

describe("R-3.6.65: editing a cell", () => {
  it("opens the cell's own editor on a click, its text the cell's, the main selection with its caret", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("Tea");
    expect(g.cell(1, 0)?.classList.contains("cm-table__cell--editing")).toBe(true);
    expect(g.view.state.selection.main.head).toBe(TABLE.indexOf("Tea") + 3);
    expect(tableActive(g.view)).toBe(true);
    // The handles stay in the cell around its editor.
    expect(g.cell(1, 0)?.querySelector(".cm-table__row-menu")).not.toBeNull();
  });

  it("writes typing into the note at the cell's place, a typed | as \\| so the row keeps its cells", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.type(" a|b");
    expect(g.doc()).toContain("| Tea a\\|b  | 3    |");
    const parsed = coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table;
    expect(parsed?.rows.map((r) => r.cells.length)).toEqual([2, 2, 2]);
    // An escaped pipe typed as such stays as typed.
    expect(cellInput("|", "\\")).toBe("|");
    expect(cellInput("a\nb|", "")).toBe("a b\\|");
  });

  it("keeps the same editor across the core's parse and an outside change elsewhere and in its own text", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    const first = g.editor();
    g.type("s");
    await settle();
    expect(g.editor()).toBe(first);
    // An agent writes above the table and into the cell being edited.
    g.view.dispatch({ changes: [{ from: 0, insert: "Agent\n" }, { from: TABLE.indexOf("Tea") + 3, insert: "!" }] });
    await settle();
    expect(g.editor()).toBe(first);
    // The agent's "!" went where it wrote it: between "Tea" and the "s" typed since.
    expect(first?.state.doc.toString()).toBe("Tea!s");
    // Other cells follow the outside change.
    g.view.dispatch({ changes: { from: g.doc().indexOf("Cake"), to: g.doc().indexOf("Cake") + 4, insert: "Pie" } });
    await settle();
    expect(g.cell(2, 0)?.textContent).toBe("Pie");
    expect(g.editor()).toBe(first);
  });

  it("sends the format keys to the editor, and Mod+Z to the note's undo", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.press("b", { ctrlKey: true });
    g.press("i", { ctrlKey: true });
    g.press("k", { ctrlKey: true });
    expect(g.log.formats).toEqual(["Mod-b", "Mod-i", "Mod-k"]);
    g.type("x");
    expect(g.doc()).toContain("Teax");
    g.press("z", { ctrlKey: true });
    expect(g.doc()).toBe(TABLE);
    expect(g.editor()?.state.doc.toString()).toBe("Tea");
    g.press("z", { ctrlKey: true, shiftKey: true });
    expect(g.doc()).toContain("Teax");
  });

  it("focusEditor puts the focus back in the cell being edited", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    focusEditor(g.view);
    expect(g.editor()?.hasFocus ?? false).toBe(g.editor()?.contentDOM === g.editor()?.root.activeElement);
  });
});

describe("R-3.6.65: keys in a cell (§3.5)", () => {
  it("Tab and Shift+Tab go to the next and previous cell, row by row", async () => {
    const g = grid(TABLE);
    g.click(0, 1);
    await settle();
    g.press("Tab");
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("Tea");
    g.press("Tab", { shiftKey: true });
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("Cost");
  });

  it("Tab in the last cell adds a row and edits its first cell, one undo step", async () => {
    const g = grid(TABLE);
    g.click(2, 1);
    await settle();
    g.press("Tab");
    await settle();
    const rows = coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table?.rows;
    expect(rows?.length).toBe(4);
    expect(g.log.said).toContain("table.announce.rowAdded");
    expect(g.cell(3, 0)?.classList.contains("cm-table__cell--editing")).toBe(true);
    undo(g.view);
    expect(g.doc()).toBe(TABLE);
  });

  it("Enter goes down a cell and adds a row on the last; Shift+Enter goes up", async () => {
    const g = grid(TABLE);
    g.click(1, 1);
    await settle();
    g.press("Enter");
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("5");
    g.press("Enter", { shiftKey: true });
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("3");
    g.press("Enter");
    await settle();
    g.press("Enter");
    await settle();
    expect(coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table?.rows.length).toBe(4);
    expect(g.cell(3, 1)?.classList.contains("cm-table__cell--editing")).toBe(true);
  });

  it("Mod+Enter inserts a row below the cell's and edits it", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.press("Enter", { ctrlKey: true });
    await settle();
    expect(g.doc().split("\n")[5]).toMatch(/^\|\s+\|\s+\|$/u);
    expect(g.cell(2, 0)?.classList.contains("cm-table__cell--editing")).toBe(true);
  });

  it("an arrow at the text's edge goes to the next or previous cell", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.press("ArrowRight");
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("3");
    expect(g.editor()?.state.selection.main.head).toBe(0);
    g.press("ArrowLeft");
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("Tea");
    expect(g.editor()?.state.selection.main.head).toBe(3);
  });

  it("Escape stops editing, the cell focused; Escape again leaves the table for the line after it", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.press("Escape");
    await settle();
    expect(g.editor()).toBeNull();
    expect(g.cell(1, 0)?.classList.contains("cm-table__cell--current")).toBe(true);
    expect(g.cell(1, 0)?.getAttribute("tabindex")).toBe("0");
    g.key(g.cell(1, 0), "Escape");
    await settle();
    expect(tableActive(g.view)).toBe(false);
    expect(g.view.state.selection.main.head).toBe(TABLE.indexOf("\n\nafter") + 1);
  });

  it("an arrow past the table's top or bottom leaves it", async () => {
    const g = grid(TABLE);
    g.click(0, 0);
    await settle();
    g.press("ArrowUp");
    await settle();
    expect(tableActive(g.view)).toBe(false);
    expect(g.view.state.selection.main.head).toBe("Intro\n".length);
    g.click(2, 0);
    await settle();
    expect([g.editor()?.state.doc.toString(), g.editor()?.state.selection.main.head]).toEqual(["Cake", 4]);
    g.press("ArrowDown");
    await settle();
    expect(g.view.state.selection.main.head).toBe(TABLE.indexOf("\n\nafter") + 1);
  });

  it("leaving a table that ends the note below gives it a line after", async () => {
    const g = grid("| a | b |\n| - | - |\n| c | d |");
    g.click(1, 1);
    await settle();
    g.press("ArrowDown");
    await settle();
    expect(g.doc()).toBe("| a | b |\n| - | - |\n| c | d |\n");
    expect(g.view.state.selection.main.head).toBe(g.doc().length);
  });

  it("Arrow down on the line above a table, or up on the line below, edits its nearest row", async () => {
    const g = grid(TABLE, 1);
    g.view.dispatch({ selection: { anchor: "Intro\n".length } });
    g.key(g.view.contentDOM, "ArrowDown");
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("Name");
    g.view.dispatch({ selection: { anchor: TABLE.indexOf("\n\nafter") + 1 } });
    g.view.focus();
    await settle();
    g.key(g.view.contentDOM, "ArrowUp");
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("Cake");
  });
});

describe("R-3.6.65: navigating the grid", () => {
  it("moves between cells with the arrows, Home and End; Enter edits; a typed character is added at the end", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.press("Escape");
    g.key(g.cell(1, 0), "ArrowRight");
    expect(g.cell(1, 1)?.classList.contains("cm-table__cell--current")).toBe(true);
    g.key(g.cell(1, 1), "ArrowDown");
    g.key(g.cell(2, 1), "Home");
    expect(g.cell(2, 0)?.classList.contains("cm-table__cell--current")).toBe(true);
    g.key(g.cell(2, 0), "End", { ctrlKey: true });
    expect(g.cell(2, 1)?.classList.contains("cm-table__cell--current")).toBe(true);
    g.key(g.cell(2, 1), "Home", { ctrlKey: true });
    expect(g.cell(0, 0)?.classList.contains("cm-table__cell--current")).toBe(true);
    g.key(g.cell(0, 0), "x");
    await settle();
    expect(g.editor()?.state.doc.toString()).toBe("Namex");
    expect(g.doc()).toContain("| Namex | Cost |");
    g.press("Escape");
    g.key(g.cell(0, 0), "F2");
    expect(g.editor()).not.toBeNull();
  });

  it("selects cells with Shift and the arrows; copying gives their text as tab-separated text; Delete empties them", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.press("Escape");
    g.key(g.cell(1, 0), "ArrowRight", { shiftKey: true });
    g.key(g.cell(1, 1), "ArrowDown", { shiftKey: true });
    expect(g.cells().filter((c) => c.classList.contains("cm-table__cell--selected")).map((c) => c.textContent)).toEqual(["Tea", "3", "Cake", "5"]);
    const data = new Map<string, string>();
    const copy = new Event("copy", { bubbles: true, cancelable: true }) as ClipboardEvent;
    Object.defineProperty(copy, "clipboardData", { value: { setData: (type: string, value: string) => data.set(type, value) } });
    g.cell(2, 1)?.dispatchEvent(copy);
    expect(data.get("text/plain")).toBe("Tea\t3\nCake\t5");
    g.key(g.cell(2, 1), "Delete");
    await settle();
    const table = coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table;
    expect(table?.rows.slice(1).flatMap((r) => r.cells.map((c) => g.doc().slice(c.start, c.end)))).toEqual(["", "", "", ""]);
    expect(g.log.said).toContain("table.announce.cleared");
    // Undo and redo while navigating are the note's.
    g.key(g.cell(2, 1), "z", { ctrlKey: true });
    expect(g.doc()).toBe(TABLE);
    g.key(g.cell(2, 1), "z", { ctrlKey: true, shiftKey: true });
    expect(g.doc()).not.toBe(TABLE);
    g.key(g.cell(2, 1), "z", { ctrlKey: true });
    g.key(g.cell(2, 1), "y", { ctrlKey: true });
    expect(g.doc()).not.toBe(TABLE);
  });

  it("extends the selection with a Shift+click", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.click(2, 1, { shiftKey: true });
    expect(g.cells().filter((c) => c.getAttribute("aria-selected") === "true").length).toBe(4);
  });
});

describe("R-3.6.65: handles and menus (§3.3)", () => {
  it("adds a column and a row at the edges, the new first cell edited", async () => {
    const g = grid(TABLE);
    g.button("cm-table__add-column")?.click();
    await settle();
    expect(g.doc()).toContain("| Name | Cost |     |");
    expect(g.cell(0, 2)?.classList.contains("cm-table__cell--editing")).toBe(true);
    g.button("cm-table__add-row")?.click();
    await settle();
    expect(coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table?.rows.length).toBe(4);
    expect(g.log.said).toEqual(["table.announce.columnAdded", "table.announce.rowAdded"]);
  });

  it("inserts a column or a row between others", async () => {
    const g = grid(TABLE);
    g.button("cm-table__insert-column", 0, 0)?.click();
    await settle();
    expect(coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table?.alignments.length).toBe(3);
    g.button("cm-table__insert-row", 1, 0)?.click();
    await settle();
    expect(coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table?.rows.length).toBe(4);
  });

  it("a body row's menu inserts, moves and deletes it; the header row's only inserts below", async () => {
    const g = grid(TABLE);
    g.button("cm-table__row-menu", 1, 0)?.click();
    const menu = g.log.menus.at(-1);
    expect(menu?.label).toBe("table.rowMenu");
    expect(menu?.items.map((i) => i.label)).toEqual(["table.insertRowAbove", "table.insertRowBelow", "table.moveDown", "table.deleteRow"]);
    menu?.items.find((i) => i.key === "down")?.onSelect();
    await settle();
    expect(g.doc()).toContain("| Cake | 5    |\n| Tea  | 3    |");
    g.button("cm-table__row-menu", 0, 0)?.click();
    expect(g.log.menus.at(-1)?.items.map((i) => i.label)).toEqual(["table.insertRowBelow"]);
    g.button("cm-table__row-menu", 2, 0)?.click();
    g.log.menus.at(-1)?.items.find((i) => i.key === "delete")?.onSelect();
    await settle();
    expect(g.doc()).not.toContain("Tea");
  });

  it("a column's menu has its alignment as a choice, and aligns it", async () => {
    const g = grid(TABLE);
    g.button("cm-table__column-menu", 0, 1)?.click();
    const items = g.log.menus.at(-1)?.items ?? [];
    expect(items.filter((i) => i.group === "align").map((i) => [i.key, i.checked])).toEqual([
      ["align-left", false],
      ["align-center", false],
      ["align-right", false],
      ["align-none", true],
    ]);
    expect(items.map((i) => i.key)).toEqual(["left", "right", "moveLeft", "align-left", "align-center", "align-right", "align-none", "delete"]);
    items.find((i) => i.key === "align-right")?.onSelect();
    await settle();
    expect(g.doc()).toContain("| ---- | ---: |");
    expect(g.cell(1, 1)?.style.textAlign).toBe("right");
    // A one-column table's column can't be deleted.
    const one = grid("| a |\n| - |\n| b |\n");
    one.button("cm-table__column-menu", 0, 0)?.click();
    expect(one.log.menus.at(-1)?.items.some((i) => i.key === "delete")).toBe(false);
  });

  it("the table's menu tidies, copies it as markdown, deletes it, and shows it as text until the cursor leaves it", async () => {
    const g = grid("| a | bb |\n|-|-|\n| ccc | d |\n\nafter");
    g.button("cm-table__corner")?.click();
    const items = g.log.menus.at(-1)?.items ?? [];
    expect(items.map((i) => i.label)).toEqual(["table.tidy", "table.editAsText", "table.copyMarkdown", "table.deleteTable"]);
    items.find((i) => i.key === "tidy")?.onSelect();
    await settle();
    expect(g.doc().split("\n").slice(0, 3)).toEqual(["| a   | bb  |", "| --- | --- |", "| ccc | d   |"]);
    items.find((i) => i.key === "copy")?.onSelect();
    expect(g.log.copied).toEqual([g.doc().split("\n\n")[0]]);
    g.button("cm-table__corner")?.click();
    g.log.menus.at(-1)?.items.find((i) => i.key === "asText")?.onSelect();
    await settle();
    expect(g.view.dom.querySelector(".cm-table")).toBeNull();
    expect(g.view.contentDOM.textContent).toContain("| --- | --- |");
    g.view.dispatch({ selection: { anchor: g.doc().length } });
    await settle();
    expect(g.view.dom.querySelector(".cm-table")).not.toBeNull();
    g.button("cm-table__corner")?.click();
    g.log.menus.at(-1)?.items.find((i) => i.key === "delete")?.onSelect();
    await settle();
    expect(g.doc()).toBe("after");
    undo(g.view);
    expect(g.doc()).toContain("| ccc | d   |");
  });

  it("a menu closed with Escape gives the focus back to the cell", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.press("m", { altKey: true });
    g.press("M", { altKey: true, shiftKey: true });
    expect(g.log.menus.map((m) => m.label)).toEqual(["table.rowMenu", "table.columnMenu"]);
    g.log.menus.at(-1)?.onClose(true);
    expect(g.editor()).not.toBeNull();
  });
});

describe("R-3.6.65: paste (§3.6)", () => {
  const clipboard = (types: Record<string, string>) => {
    const event = new Event("paste", { bubbles: true, cancelable: true }) as ClipboardEvent;
    Object.defineProperty(event, "clipboardData", { value: { getData: (type: string) => types[type] ?? "", files: [] } });
    return event;
  };

  it("fills cells from the edited one, the table growing as needed, in one undo step", async () => {
    const g = grid(TABLE);
    g.click(2, 1);
    await settle();
    g.editor()?.contentDOM.dispatchEvent(clipboard({ "text/plain": "7\t8\n9\t10\n" }));
    await settle();
    expect(tableSize(g.doc())).toEqual({ columns: 3, rows: 4 });
    expect(g.log.said).toContain('table.announce.pasted {"rows":2,"columns":2}');
    undo(g.view);
    expect(g.doc()).toBe(TABLE);
  });

  it("pastes plain text into the cell as one line, its pipes escaped", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.editor()?.contentDOM.dispatchEvent(clipboard({ "text/plain": "a|b\nc" }));
    // The cell's padding after its text stays as it was: typing and pasting are plain text edits.
    expect(g.doc()).toContain("| Teaa\\|b c  | 3    |");
  });

  it("outside a table, two rows and two columns make a new table; less pastes as text", async () => {
    const g = grid("Notes\n", 6);
    expect(pasteAsTable(g.view, { getData: (type) => (type === "text/plain" ? "a\tb\nc\td" : "") })).toBe(true);
    await settle();
    const table = coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table;
    expect(table?.rows.map((r) => r.cells.map((c) => g.doc().slice(c.start, c.end)))).toEqual([
      ["a", "b"],
      ["c", "d"],
    ]);
    expect(pasteAsTable(g.view, { getData: (type) => (type === "text/plain" ? "a\tb" : "") })).toBe(false);
  });

  /** Each table the core reads in the text: its rows' cells' texts. */
  const tables = (text: string) =>
    (coreParse("a.md", text).blocks ?? []).filter((b) => b.kind === "table").map((b) => b.table?.rows.map((r) => r.cells.map((c) => text.slice(c.start, c.end).trim())));
  const CELLS = { getData: (type: string) => (type === "text/plain" ? "a\tb\nc\td" : "") };

  it("in a code block, tab-indented text pastes as the code it is, no table made", () => {
    const code = "func main() {\n\tfmt.Println(1)\n}";
    const text = "```go\nx\n```\n\nafter";
    const g = grid(text, 7);
    expect(pasteAsTable(g.view, { getData: (type) => (type === "text/plain" ? code : "") })).toBe(false);
    g.view.dispatch({ selection: { anchor: text.length } });
    expect(pasteAsTable(g.view, { getData: (type) => (type === "text/plain" ? code : "") })).toBe(true);
  });

  // R-3.6.65 (review question app-ui-editor@1186e738/tableGrid.ts:906, assumed 2026-12-02, not
  // confirmed) changed this case: a table shown as text took a second table after it; now the paste is its plain text, as in
  // Source mode.
  it("in a table shown as text, cells paste as their plain text, as in Source mode: no table made, nothing filled", async () => {
    const g = grid(TABLE);
    g.button("cm-table__corner")?.click();
    g.log.menus.at(-1)?.items.find((i) => i.key === "asText")?.onSelect();
    await settle();
    const head = g.view.state.selection.main.head;
    expect(tableAt(g.view.state, head)).not.toBeNull();
    expect(pasteAsTable(g.view, CELLS)).toBe(false);
    // The editor's own paste then puts the plain text in at the cursor.
    g.view.contentDOM.dispatchEvent(clipboard({ "text/plain": "a\tb\nc\td" }));
    await settle();
    expect(g.doc()).toBe(TABLE.slice(0, head) + "a\tb\nc\td" + TABLE.slice(head));
    expect(g.log.said).toEqual([]);
  });

  it("over a selection inside a line, only the selection is replaced, the text around kept", async () => {
    const g = grid("Budget for Q3: TBD (draft)", 0);
    g.view.dispatch({ selection: { anchor: 15, head: 18 } });
    expect(pasteAsTable(g.view, CELLS)).toBe(true);
    await settle();
    expect(g.doc().startsWith("Budget for Q3: \n\n| a")).toBe(true);
    expect(g.doc().endsWith("|\n\n (draft)")).toBe(true);
    expect(tables(g.doc())).toEqual([[["a", "b"], ["c", "d"]]]);
  });

  /** Pastes CELLS into "Notes" with the core's new-table op, then its fill, failing with `failure`. */
  async function* pastesFailingWith(failure: Error) {
    for (const overrides of [{ newTable: () => Promise.reject(failure) }, { edit: () => Promise.reject(failure) }] satisfies Partial<TableHooks>[]) {
      const g = grid("Notes\n", 6, overrides);
      expect(pasteAsTable(g.view, CELLS)).toBe(true);
      await settle();
      expect(g.doc()).toBe("Notes\n");
      yield g;
    }
  }

  it("a paste the core or the bridge fails on writes nothing and is reported (E9)", async () => {
    for await (const g of pastesFailingWith(new Error("bridge down"))) {
      expect(g.log.reported).toEqual([new Error("bridge down")]);
      expect(g.log.said).toEqual([]);
    }
  });

  it("cells the core refuses outside a table (over its size limit) write nothing and say so, not reported (E9)", async () => {
    for await (const g of pastesFailingWith(new CoreError("invalid", "too large"))) {
      expect(g.log.said).toEqual(["table.announce.failed"]);
      expect(g.log.reported).toEqual([]);
    }
  });

  it("a refused fill writes nothing and says so, not that it pasted", async () => {
    const g = grid(TABLE, undefined, { edit: () => Promise.reject(new CoreError("invalid")) });
    g.click(2, 1);
    await settle();
    g.editor()?.contentDOM.dispatchEvent(clipboard({ "text/plain": "7\t8\n9\t10\n" }));
    await settle();
    expect(g.doc()).toBe(TABLE);
    expect(g.log.said).toEqual(["table.announce.failed"]);
    expect(g.log.reported).toEqual([]);
  });
});

describe("R-3.6.65: a table op the core refuses, fails on, or answers after the text changed", () => {
  /** Opens row 1's menu and picks Insert row below. */
  const insertBelow = async (g: ReturnType<typeof grid>) => {
    g.click(1, 0);
    await settle();
    g.press("m", { altKey: true });
    g.log.menus.at(-1)?.items.find((i) => i.key === "below")?.onSelect();
  };

  it("a refusal (the core's invalid) writes nothing and says so", async () => {
    const g = grid(TABLE, undefined, { edit: () => Promise.reject(new CoreError("invalid", "no table")) });
    await insertBelow(g);
    await settle();
    expect(g.doc()).toBe(TABLE);
    expect(g.log.said).toEqual(["table.announce.failed"]);
    expect(g.log.reported).toEqual([]);
  });

  it("any other failure is reported as well (E9)", async () => {
    const failure = new CoreError("internal", "panicked");
    const g = grid(TABLE, undefined, { edit: () => Promise.reject(failure) });
    await insertBelow(g);
    await settle();
    expect(g.doc()).toBe(TABLE);
    expect(g.log.said).toEqual(["table.announce.failed"]);
    expect(g.log.reported).toEqual([failure]);
  });

  /** Hooks whose first table op waits until `release` is called; later ones answer at once. */
  const held = () => {
    const gate: { release: () => void; calls: number } = { release: () => undefined, calls: 0 };
    const edit: TableHooks["edit"] = (t, line, op) => {
      gate.calls += 1;
      if (gate.calls > 1) return Promise.resolve(coreEditTable(t, line, op));
      return new Promise((resolve) => {
        gate.release = () => {
          resolve(coreEditTable(t, line, op));
        };
      });
    };
    return { gate, edit };
  };

  it("text written above the table meanwhile: the op is asked again of the same table where it is now", async () => {
    const { gate, edit } = held();
    const g = grid(TABLE, undefined, { edit });
    await insertBelow(g);
    g.view.dispatch({ changes: { from: 0, insert: "A line above\n\n" } });
    await settle();
    gate.release();
    await settle();
    expect(gate.calls).toBe(2);
    expect(g.doc().startsWith("A line above\n\nIntro\n\n| Name")).toBe(true);
    expect(tableSize(g.doc())).toEqual({ columns: 2, rows: 4 });
    expect(g.log.said).toEqual(["table.announce.rowAdded"]);
  });

  it("the table gone meanwhile: nothing is written and that is said", async () => {
    const { gate, edit } = held();
    const g = grid(TABLE, undefined, { edit });
    await insertBelow(g);
    const from = TABLE.indexOf("| Name");
    g.view.dispatch({ changes: { from, to: TABLE.indexOf("\n\nafter") } });
    await settle();
    gate.release();
    await settle();
    expect(g.doc()).toBe("Intro\n\n\n\nafter");
    expect(g.log.said).toEqual(["table.announce.failed"]);
  });
});

describe("R-3.6.66: Insert table", () => {
  it("writes the core's table of the size picked, its first header cell edited", async () => {
    const g = grid("Notes", 5);
    await insertTable(g.view, 3, 4);
    await settle();
    expect(tableSize(g.doc())).toEqual({ columns: 3, rows: 4 });
    expect(g.doc().startsWith("Notes\n\n| ")).toBe(true);
    expect(g.cell(0, 0)?.classList.contains("cm-table__cell--editing")).toBe(true);
  });

  it("makes a table of tab-separated text selected", async () => {
    const g = grid("a\tb\nc\td", 0);
    g.view.dispatch({ selection: { anchor: 0, head: 7 } });
    await insertTable(g.view, 3, 3);
    await settle();
    expect(coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table?.rows.length).toBe(2);
    expect(g.doc()).not.toContain("\t");
  });

  it("from an edited cell, the new table goes after the cell's table, which stays whole", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    expect(g.editor()).not.toBeNull();
    await insertTable(g.view, 2, 2);
    await settle();
    const parsed = (coreParse("a.md", g.doc()).blocks ?? []).filter((b) => b.kind === "table").map((b) => b.table?.rows.length);
    expect(parsed).toEqual([3, 2]);
    expect(g.doc().startsWith(TABLE.slice(0, TABLE.indexOf("\n\nafter")))).toBe(true);
    expect(g.doc().endsWith("|\n\nafter")).toBe(true);
  });

  it("makes a table of tab-separated text selected inside lines, the text before and after it kept", async () => {
    const g = grid("Intro: a\tb\nc\td tail", 0);
    g.view.dispatch({ selection: { anchor: 7, head: 14 } });
    await insertTable(g.view, 3, 3);
    await settle();
    expect(g.doc().startsWith("Intro: \n\n| a")).toBe(true);
    expect(g.doc().endsWith("|\n\n tail")).toBe(true);
    expect(coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table?.rows.length).toBe(2);
  });
});

describe("R-3.6.65: the palette, find and Source mode", () => {
  it("offers the table's commands while a cell is edited or focused, and runs them", async () => {
    const g = grid(TABLE);
    expect(g.log.commands).toBeNull();
    g.click(1, 0);
    await settle();
    expect(g.log.commands?.map((c) => c.id)).toEqual([
      "table-row-above",
      "table-row-below",
      "table-row-down",
      "table-row-delete",
      "table-column-left",
      "table-column-right",
      "table-column-move-right",
      "table-align-left",
      "table-align-center",
      "table-align-right",
      "table-align-none",
      "table-column-delete",
      "table-tidy",
      "table-as-text",
    ]);
    g.log.commands?.find((c) => c.id === "table-row-below")?.run();
    await settle();
    expect(coreParse("a.md", g.doc()).blocks?.find((b) => b.kind === "table")?.table?.rows.length).toBe(4);
    g.press("Escape");
    g.key(g.cell(2, 0), "Escape");
    await settle();
    expect(g.log.commands).toBeNull();
  });

  it("opens the cell a selection lands in (find's match), the match selected", async () => {
    const g = grid(TABLE, 0);
    const at = TABLE.indexOf("Cake");
    g.view.dispatch({ selection: { anchor: at + 1, head: at + 3 }, userEvent: "select.search" });
    await settle();
    const editor = g.editor();
    expect(editor?.state.doc.toString()).toBe("Cake");
    expect([editor?.state.selection.main.from, editor?.state.selection.main.to]).toEqual([1, 3]);
  });

  it("closes the cell's editor in Source mode", async () => {
    const g = grid(TABLE);
    g.click(1, 0);
    await settle();
    g.view.dispatch({ effects: setRaw.of(true) });
    await settle();
    expect(g.editor()).toBeNull();
    expect(tableActive(g.view)).toBe(false);
  });
});
