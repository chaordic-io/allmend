// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.65 through the note editor (docs/proposals/visual-tables.md): the grid's menus as the app's
// menu, its announcements in the note's live region, the palette's table commands, Bold in a cell,
// paste of cells outside a table (Mod+Shift+V keeping the text) and the touch rule's long press.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import type { NotePath } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { coreParse } from "../../test/coreParse";
import { cssRule } from "../../test/css";
import { openNoteWithText } from "../../test/editor";
import { present } from "../../test/render";
import { contextCommands } from "../contextCommands";
import { LONG_PRESS_MS } from "../ui/touch";
import { installContextMenuRule } from "../ui/contextMenu";

const PATH = "notes/Prices.md" as NotePath;
const TEXT = "# Prices\n\n| Item | Cost |\n| ---- | ---- |\n| Tea  | 3    |\n\nEnd.\n";

async function openTable(text = TEXT) {
  const { core, root, editor, live } = await openNoteWithText(PATH, text);
  const cell = (row: number, col: number) => present(root.querySelector<HTMLElement>(`.cm-table [data-row="${String(row)}"][data-cell="${String(col)}"]`));
  const cellEditor = () => {
    const dom = root.querySelector<HTMLElement>(".cm-table__cell-editor");
    return dom === null ? null : EditorView.findFromDOM(dom);
  };
  return { core, root, editor, cell, cellEditor, live };
}

/** A touch held still on `target` for the long press (the touch rule), on fake timers. */
function longPress(target: Element): void {
  vi.useFakeTimers();
  try {
    const down = new MouseEvent("pointerdown", { bubbles: true }) as MouseEvent & { pointerType: string };
    Object.defineProperty(down, "pointerType", { value: "touch" });
    target.dispatchEvent(down);
    act(() => {
      vi.advanceTimersByTime(LONG_PRESS_MS);
    });
  } finally {
    vi.useRealTimers();
  }
}

const paste = (target: Element, types: Record<string, string>) => {
  const event = new Event("paste", { bubbles: true, cancelable: true }) as ClipboardEvent;
  Object.defineProperty(event, "clipboardData", { value: { getData: (type: string) => types[type] ?? "", files: [] } });
  target.dispatchEvent(event);
};

describe("R-3.6.65: tables in the note editor", () => {
  it("opens a row's menu as the app's menu, runs its action and says what it did", async () => {
    const { root, editor, cell, live } = await openTable();
    await act(async () => {
      present(cell(1, 0).querySelector<HTMLElement>(".cm-table__row-menu")).click();
      await Promise.resolve();
    });
    const menu = screen.getByRole("menu", { name: en["table.rowMenu"] });
    expect(within(menu).getAllByRole("menuitem").map((i) => i.textContent)).toEqual([en["table.insertRowAbove"], en["table.insertRowBelow"], en["table.deleteRow"]]);
    fireEvent.click(within(menu).getByRole("menuitem", { name: en["table.insertRowBelow"] }));
    await waitFor(() => {
      expect(editor.state.doc.toString()).toContain("| Tea  | 3    |\n|      |      |\n");
    });
    // (Every other announcement ends in a no-break space, so the same words twice are said twice.)
    expect(live().textContent.trim()).toBe(en["table.announce.rowAdded"]);
    // The focus follows to the new row's cell, as a menu's action leaves it: focused, not edited.
    await waitFor(() => {
      expect(root.querySelector('.cm-table [data-row="2"][data-cell="0"]')?.classList.contains("cm-table__cell--current")).toBe(true);
    });
  });

  it("offers the table's commands to the palette while a cell is edited, and Bold acts on the cell", async () => {
    const { editor, cell, cellEditor } = await openTable();
    // The note's own "Make into tasks" is listed while it is open (R-3.6.136); the table's are not yet.
    expect(contextCommands().filter((c) => c.id.startsWith("table-"))).toEqual([]);
    act(() => {
      fireEvent.mouseDown(cell(1, 0));
    });
    await waitFor(() => {
      expect(contextCommands().map((c) => c.label)).toContain(en["table.command.rowBelow"]);
    });
    // Mod+B in the cell: the toolbar's Bold on the cell's text, which the cell's editor follows.
    act(() => {
      present(cellEditor()).dispatch({ selection: { anchor: 0, head: 3 } });
    });
    act(() => {
      present(cellEditor()).contentDOM.dispatchEvent(new KeyboardEvent("keydown", { key: "b", ctrlKey: true, bubbles: true, cancelable: true }));
    });
    await waitFor(() => {
      expect(editor.state.doc.toString()).toContain("| **Tea**  | 3    |");
    });
    expect(cellEditor()?.state.doc.toString()).toBe("**Tea**");
  });

  it("pastes cells outside a table as a new table, and as text after Mod+Shift+V", async () => {
    const { editor } = await openTable("Notes\n");
    act(() => {
      editor.dispatch({ selection: { anchor: editor.state.doc.length } });
    });
    act(() => {
      editor.contentDOM.dispatchEvent(new KeyboardEvent("keydown", { key: "V", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
      paste(editor.contentDOM, { "text/plain": "a\tb\nc\td" });
    });
    // Plain paste: the text as it is, no table.
    expect(editor.state.doc.toString()).toBe("Notes\na\tb\nc\td");
    expect((coreParse(PATH, editor.state.doc.toString()).blocks ?? []).some((b) => b.kind === "table")).toBe(false);
    act(() => {
      paste(editor.contentDOM, { "text/plain": "a\tb\nc\td" });
    });
    await waitFor(() => {
      expect((coreParse(PATH, editor.state.doc.toString()).blocks ?? []).some((b) => b.kind === "table")).toBe(true);
    });
  });

  it("opens a cell's row menu on a long press (the touch rule)", async () => {
    const { cell } = await openTable();
    longPress(cell(1, 1));
    expect(await screen.findByRole("menu", { name: en["table.rowMenu"] })).toBeInTheDocument();
  });

  it("R-3.6.148: keeps the web view's menu in the note's text, none on a cell, and the cell's long press still opens its row menu", async () => {
    const { editor, cell, cellEditor } = await openTable();
    const stopRule = installContextMenuRule(document);
    try {
      const rightClick = (target: Element) => target.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true }));
      // The note's text is text being edited: spelling suggestions and paste stay the system's.
      expect(rightClick(present(editor.contentDOM.querySelector(".cm-line")))).toBe(true);
      // A cell is the grid's widget, not text being edited: no "Open link" or "Copy URL" there.
      expect(rightClick(cell(1, 1))).toBe(false);
      expect(screen.queryByRole("menu")).toBeNull();
      longPress(cell(1, 1));
      expect(await screen.findByRole("menu", { name: en["table.rowMenu"] })).toBeInTheDocument();
      // The contextmenu a long press may send afterwards opens nothing more: the row menu stays the only one.
      expect(rightClick(cell(1, 1))).toBe(false);
      expect(screen.getAllByRole("menu").map((m) => m.getAttribute("aria-label"))).toEqual([en["table.rowMenu"]]);
      fireEvent.keyDown(screen.getByRole("menu", { name: en["table.rowMenu"] }), { key: "Escape" });
      await waitFor(() => {
        expect(screen.queryByRole("menu")).toBeNull();
      });
      // A cell being edited is text being edited, inside the grid's widget: the system's menu stays.
      // A new press, as a browser sends it (pointerdown, then mousedown), starts the edit.
      act(() => {
        cell(1, 1).dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
        fireEvent.mouseDown(cell(1, 1));
      });
      await waitFor(() => {
        expect(cellEditor()).not.toBeNull();
      });
      expect(rightClick(present(cellEditor()).contentDOM)).toBe(true);
    } finally {
      stopRule();
    }
  });
});

describe("R-3.6.65: a grid grown by a row and a column", () => {
  // Reported 2026-12-21 (docs/tasks/review-answers-2026-12-21/09): after a row and a column were
  // added, a press on the new last row or column opened no cell, the grid's listener still reading
  // the size it was first drawn at.
  const SQUARE = "# Prices\n\n| A | B | C |\n| - | - | - |\n| a | b | c |\n| d | e | f |\n\nEnd.\n";
  const grown = (doc: string) => {
    const rows = doc.split("\n").filter((line) => line.startsWith("|"));
    return { rows: rows.length - 1, cols: (rows[0]?.split("|").length ?? 2) - 2 };
  };

  const escape = (target: Element) => target.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));

  /** Leaves the table as the keyboard does (Escape stops editing, Escape again leaves): the cursor in the text after it. */
  async function leaveTable(root: ParentNode) {
    const open = root.querySelector<HTMLElement>(".cm-table__cell-editor");
    if (open !== null) {
      act(() => {
        escape(present(EditorView.findFromDOM(open)).contentDOM);
      });
      await waitFor(() => {
        expect(root.querySelector(".cm-table__cell-editor")).toBeNull();
      });
    }
    const current = root.querySelector<HTMLElement>(".cm-table__cell--current");
    if (current !== null) {
      act(() => {
        escape(current);
      });
    }
    await waitFor(() => {
      expect(root.querySelector(".cm-table__cell--current")).toBeNull();
    });
  }

  /** Presses the cell at (row, col) and expects its own editor to open. */
  async function pressOpens(t: Awaited<ReturnType<typeof openTable>>, row: number, col: number) {
    act(() => {
      t.cell(row, col).dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
      fireEvent.mouseDown(t.cell(row, col));
    });
    await waitFor(() => {
      const dom = t.root.querySelector<HTMLElement>(".cm-table__cell-editor");
      const td = dom?.closest<HTMLElement>("td, th");
      expect([td?.dataset["row"], td?.dataset["cell"]]).toEqual([String(row), String(col)]);
    });
    await leaveTable(t.root);
  }

  interface Size {
    readonly rows: number;
    readonly cols: number;
  }

  /** Runs `add`, waits for the grid to grow to `want`, then presses the new last row's and last column's cells, the cursor outside the table. */
  async function grows(t: Awaited<ReturnType<typeof openTable>>, add: () => Promise<void>, want: Size) {
    await add();
    await waitFor(() => {
      expect(grown(t.editor.state.doc.toString())).toEqual(want);
    });
    // The focus follows to a cell of what was added, as the action leaves it.
    await waitFor(() => {
      const current = t.root.querySelector<HTMLElement>(".cm-table__cell--current");
      expect(current?.dataset["row"] === String(want.rows - 1) || current?.dataset["cell"] === String(want.cols - 1)).toBe(true);
    });
    await leaveTable(t.root);
    await pressOpens(t, want.rows - 1, 0);
    await pressOpens(t, 1, want.cols - 1);
    await pressOpens(t, want.rows - 1, want.cols - 1);
  }

  /** Clicks a handle or a menu's item, letting what it starts settle. */
  const press = async (target: HTMLElement) => {
    await act(async () => {
      target.click();
      await Promise.resolve();
    });
  };

  it("opens a cell of the new last row and column after the edge handles added them", async () => {
    const t = await openTable(SQUARE);
    const edge = (name: string) => press(present(t.root.querySelector<HTMLElement>(`.cm-table .${name}`)));
    await grows(t, () => edge("cm-table__add-row"), { rows: 4, cols: 3 });
    await grows(t, () => edge("cm-table__add-column"), { rows: 4, cols: 4 });
    await grows(t, () => edge("cm-table__add-column"), { rows: 4, cols: 5 });
    await grows(t, () => edge("cm-table__add-row"), { rows: 5, cols: 5 });
  });

  it("opens a cell of the new last row and column after the menus added them", async () => {
    const t = await openTable(SQUARE);
    /** Opens the handle's menu and chooses its item. */
    const choose = async (handle: HTMLElement, menu: string, item: string) => {
      await press(handle);
      await press(within(screen.getByRole("menu", { name: menu })).getByRole("menuitem", { name: item }));
    };
    const rowBelow = (row: number) => choose(present(t.cell(row, 0).querySelector<HTMLElement>(".cm-table__row-menu")), en["table.rowMenu"], en["table.insertRowBelow"]);
    const columnRight = (col: number) => choose(present(t.cell(0, col).querySelector<HTMLElement>(".cm-table__column-menu")), en["table.columnMenu"], en["table.insertColumnRight"]);
    await grows(t, () => rowBelow(2), { rows: 4, cols: 3 });
    await grows(t, () => columnRight(2), { rows: 4, cols: 4 });
    await grows(t, () => columnRight(3), { rows: 4, cols: 5 });
    await grows(t, () => rowBelow(3), { rows: 5, cols: 5 });
  });
});

describe("R-3.6.65: an empty row is as tall as a row of text", () => {
  // jsdom lays nothing out, so this pins the declarations; the e2e test in tables.e2e.ts measures.
  it("gives a cell's content one line of the editor's line height, with a fallback of the same height", () => {
    const lineHeight = /line-height:\s*([\d.]+);/;
    const editor = lineHeight.exec(cssRule(".cm-editor"))?.[1];
    const scroller = lineHeight.exec(cssRule(".cm-editor .cm-scroller"))?.[1];
    expect(scroller).toBe(editor);
    const content = cssRule(".cm-table__content");
    expect(content).not.toMatch(/line-height/);
    // Where the webview lacks lh (Safari before 16.4, older WebKitGTK), the em fallback applies.
    expect(content).toMatch(new RegExp(`min-height: ${String(editor)}em;\\s*min-height: 1lh;`));
  });
});
