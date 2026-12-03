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
