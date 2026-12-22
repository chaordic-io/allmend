// SPDX-License-Identifier: AGPL-3.0-or-later
// The formatting toolbar, its shortcuts, the list keys and styling on every edit, in the real
// editor (R-3.6.49 to R-3.6.51). The fake core answers `parseNote` with the real core's parse.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { EditorSelection } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import type { NotePath } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { coreNewTable, coreParse } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { present, renderApp } from "../../test/render";
import { freshModel } from "./editorFormat";
import { ariaShortcut, shortcutLabel } from "./FormatToolbar";
import { SAVE_DELAY_MS } from "./NoteEditor";
import { openedEditor } from "../../test/editor";
import { TOUCH_MEDIA } from "../ui/touch";

const PATH = "notes/Format.md" as NotePath;

async function openText(text: string) {
  const core = createDemoCore({ conflicts: false });
  core.data.notes[PATH] = { text, parsed: coreParse(PATH, text), hash: "h-format" };
  window.location.hash = `#/notes/${encodeURIComponent(PATH).replace("%2F", "/")}`;
  const view = renderApp({ core });
  const { root, editor } = await openedEditor();
  const toolbar = () => screen.getByRole("toolbar", { name: en["format.toolbar"] });
  const button = (key: keyof typeof en) => within(toolbar()).getByRole("button", { name: en[key] });
  const select = (from: number, to = from) => {
    act(() => {
      editor.dispatch({ selection: EditorSelection.range(from, to) });
    });
  };
  const text$ = () => editor.state.doc.toString();
  /** Waits until the core has parsed the editor's text as it is now. */
  const parsed = () =>
    waitFor(() => {
      expect(freshModel(editor.state)).not.toBeNull();
    });
  return { ...view, core, root, editor, toolbar, button, select, text: text$, parsed };
}

/** A key press in the text. `physical`: the key's legacy code, which CodeMirror reads for Shift+digit chords, as browsers send it. */
const key = (editor: EditorView, init: KeyboardEventInit, physical?: number) => {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  if (physical !== undefined) Object.defineProperty(event, "keyCode", { value: physical });
  act(() => {
    fireEvent(editor.contentDOM, event);
  });
};

describe("R-3.6.50: the formatting toolbar", () => {
  it("shows in the normal view and not in source mode", async () => {
    const { toolbar } = await openText("# Title\n\ntext\n");
    expect(toolbar()).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["editor.raw"] }));
    expect(screen.queryByRole("toolbar")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: en["editor.raw"] }));
    expect(screen.getByRole("toolbar")).toBeInTheDocument();
  });

  it("bolds the selection as a text edit that the normal save writes", async () => {
    const { button, select, text, core } = await openText("# T\n\nmake this bold\n");
    select(15, 19);
    await userEvent.click(button("format.bold"));
    expect(text()).toBe("# T\n\nmake this **bold**\n");
    await waitFor(
      () => {
        expect(core.applied.at(-1)?.ops[0]).toMatchObject({ kind: "write_note", path: PATH, text: "# T\n\nmake this **bold**\n" });
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
  });

  it("runs every button on the selection or the current line", async () => {
    const { button, select, text, parsed, editor } = await openText("one\n");
    const cases: [keyof typeof en, string][] = [
      ["format.italic", "*one*\n"],
      ["format.strikethrough", "~~one~~\n"],
      ["format.code", "`one`\n"],
      // Link opens the "Link to…" picker now (R-3.6.50 as amended, R-3.6.98; decision
      // 2026-11-30-linking-is-made-friendlier-…): ./LinkPicker.test.tsx.
      ["format.bullets", "- one\n"],
      ["format.numbers", "1. one\n"],
      ["format.task", "- [ ] one\n"],
      ["format.quote", "> one\n"],
    ];
    for (const [name, expected] of cases) {
      act(() => {
        editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: "one\n" } });
      });
      await parsed();
      select(0, 3);
      await userEvent.click(button(name));
      await waitFor(() => {
        expect(text()).toBe(expected);
      });
    }
  });

  it("shows the format at the cursor as pressed, from the core's parse", async () => {
    const { button, select } = await openText("## Head\n\nsome **bold** and *it*\n\n- [ ] task\n");
    select(17);
    await waitFor(() => {
      expect(button("format.bold")).toHaveAttribute("aria-pressed", "true");
    });
    expect(button("format.italic")).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByRole("button", { name: en["format.headingMenu"].replace("{current}", en["format.plain"]) })).toBeInTheDocument();
    select(3);
    await waitFor(() => {
      expect(screen.getByRole("button", { name: en["format.headingMenu"].replace("{current}", en["format.heading2"]) })).toBeInTheDocument();
    });
    select(34);
    await waitFor(() => {
      expect(button("format.task")).toHaveAttribute("aria-pressed", "true");
    });
    expect(button("format.bullets")).toHaveAttribute("aria-pressed", "false");
  });

  it("sets a heading from the heading menu, which marks the current level", async () => {
    const { select, text } = await openText("# T\n\ntitle\n");
    select(6);
    const menuButton = await screen.findByRole("button", { name: en["format.headingMenu"].replace("{current}", en["format.plain"]) });
    await userEvent.click(menuButton);
    const menu = screen.getByRole("menu", { name: en["format.heading"] });
    expect(within(menu).getByRole("menuitemradio", { name: en["format.plain"] })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(within(menu).getByRole("menuitemradio", { name: en["format.heading2"] }));
    expect(text()).toBe("# T\n\n## title\n");
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("closes the heading menu on a press in the note, or when the focus leaves it", async () => {
    // Regression: the menu stayed open over the text the user went back to typing in
    // (the WAI-ARIA menu button pattern closes it when the focus leaves).
    const { editor, button, text } = await openText("# T\n\ntitle\n");
    const menuButton = await screen.findByRole("button", { name: en["format.headingMenu"].replace("{current}", en["format.heading1"]) });
    await userEvent.click(menuButton);
    expect(screen.getByRole("menu")).toBeInTheDocument();
    fireEvent.pointerDown(editor.contentDOM);
    expect(screen.queryByRole("menu")).toBeNull();
    expect(menuButton).toHaveAttribute("aria-expanded", "false");
    // A press on the menu's own button toggles it, which the press must leave to the click.
    await userEvent.click(menuButton);
    const menu = screen.getByRole("menu");
    act(() => {
      button("format.bold").focus();
    });
    expect(screen.queryByRole("menu")).toBeNull();
    await userEvent.click(menuButton);
    expect(within(menu.ownerDocument.body).getByRole("menu")).toBeInTheDocument();
    expect(text()).toBe("# T\n\ntitle\n");
  });

  it("inserts a table of the size picked, from the keyboard and the mouse, as text the normal save writes (R-3.6.66)", async () => {
    const { toolbar, button, select, text, core } = await openText("Notes\n");
    // The last styling button, before the toolbar's Outline (R-3.6.50 and R-3.6.101 as changed on
    // 2026-12-01, docs/decisions/2026-12-01-the-outline-is-in-the-formatting-toolbar-at-its-end-apart-fr.md); it
    // inserts, so it is never shown pressed.
    expect(within(toolbar()).getAllByRole("button").at(-2)).toBe(button("format.table"));
    expect(button("format.table")).not.toHaveAttribute("aria-pressed");
    expect(button("format.table")).toHaveAttribute("title", "Insert table");
    select(2);
    act(() => {
      present(within(toolbar()).getAllByRole("button")[0]).focus();
    });
    // The button opens the size picker (docs/proposals/visual-tables.md §3.4; it wrote a 2 × 2
    // skeleton before): its grid has the focus at 3 × 3, and Enter inserts the core's table.
    await userEvent.keyboard("{End}{ArrowLeft}{Enter}");
    const size = await screen.findByRole("group", { name: en["table.picker.grid"] });
    await waitFor(() => {
      expect(size).toHaveFocus();
    });
    expect(screen.getByText("3 × 3")).toBeInTheDocument();
    await userEvent.keyboard("{ArrowDown}");
    expect(screen.getByText("3 × 4")).toBeInTheDocument();
    await userEvent.keyboard("{ArrowUp}{Enter}");
    const three = coreNewTable(3, 3);
    await waitFor(() => {
      expect(text()).toBe(`Notes\n\n${three}\n`);
    });
    expect(screen.queryByRole("dialog", { name: en["format.table"] })).toBeNull();
    await waitFor(
      () => {
        expect(core.applied.at(-1)?.ops[0]).toMatchObject({ kind: "write_note", path: PATH, text: `Notes\n\n${three}\n` });
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    // By mouse: a click on the grid's second column of the second row inserts 2 × 2, after the note's text.
    select(0);
    await userEvent.click(button("format.table"));
    const cells = (await screen.findByRole("group", { name: en["table.picker.grid"] })).querySelectorAll("[data-columns]");
    await userEvent.click(present(cells[9] as HTMLElement | undefined));
    await waitFor(() => {
      expect(text()).toBe(`Notes\n\n${coreNewTable(2, 2)}\n\n${three}\n`);
    });
  });

  it("inserts a table of any size from the picker's fields, and closes it with Escape", async () => {
    const { button, text } = await openText("Notes\n");
    await userEvent.click(button("format.table"));
    const columns = await screen.findByRole("spinbutton", { name: en["table.picker.columns"] });
    const rows = screen.getByRole("spinbutton", { name: en["table.picker.rows"] });
    fireEvent.change(columns, { target: { value: "12" } });
    fireEvent.change(rows, { target: { value: "250" } });
    // The rows are held to 100 (§Q1 (a)).
    expect(rows).toHaveValue(100);
    fireEvent.change(rows, { target: { value: "5" } });
    await userEvent.click(screen.getByRole("button", { name: en["table.picker.insert"] }));
    await waitFor(() => {
      expect(text()).toContain(coreNewTable(12, 5));
    });
    await userEvent.click(button("format.table"));
    await screen.findByRole("group", { name: en["table.picker.grid"] });
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("group", { name: en["table.picker.grid"] })).toBeNull();
  });

  it("is one tab stop, moved through with the arrow keys, Home and End", async () => {
    const { toolbar } = await openText("x\n");
    const buttons = within(toolbar()).getAllByRole("button");
    expect(buttons.filter((b) => b.tabIndex === 0)).toHaveLength(1);
    act(() => {
      present(buttons[0]).focus();
    });
    await userEvent.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(buttons[1]);
    await userEvent.keyboard("{End}");
    expect(document.activeElement).toBe(buttons.at(-1));
    await userEvent.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(buttons[0]);
    await userEvent.keyboard("{ArrowLeft}");
    expect(document.activeElement).toBe(buttons.at(-1));
    await userEvent.keyboard("{Home}");
    expect(document.activeElement).toBe(buttons[0]);
    expect(present(buttons[0]).tabIndex).toBe(0);
    // The heading menu opens with the down arrow and closes with Escape, back on its button.
    await userEvent.keyboard("{ArrowDown}");
    const menu = screen.getByRole("menu");
    await waitFor(() => {
      expect(menu.contains(document.activeElement)).toBe(true);
    });
    await userEvent.keyboard("{ArrowDown}{ArrowUp}{End}{Home}");
    expect(document.activeElement).toBe(within(menu).getAllByRole("menuitemradio")[0]);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(buttons[0]);
  });

  it("names each shortcut in its tooltip and for assistive technology", async () => {
    const { button } = await openText("x\n");
    expect(button("format.bold")).toHaveAttribute("title", "Bold (Ctrl+B)");
    expect(button("format.bold")).toHaveAttribute("aria-keyshortcuts", "Control+B");
    expect(button("format.bullets")).toHaveAttribute("title", "Bulleted list (Ctrl+Shift+8)");
    expect(button("format.quote")).toHaveAttribute("title", "Quote");
    const names = { mod: "Strg", alt: "Alt", shift: "Umschalt" };
    expect(shortcutLabel({ key: "1", alt: true }, "other", names)).toBe("Strg+Alt+1");
    expect(shortcutLabel({ key: "9", shift: true }, "mac", names)).toBe("⌘⇧9");
    expect(shortcutLabel({ key: "1", alt: true }, "mac", names)).toBe("⌘⌥1");
    expect(ariaShortcut({ key: "7", shift: true }, "mac")).toBe("Meta+Shift+7");
  });
});

/** A touch screen: the touch rule's query matches, every other query as the test window answers it. */
const touchScreen = () => {
  const answer = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((query: string) =>
    query === TOUCH_MEDIA ? ({ media: query, matches: true, addEventListener: () => undefined, removeEventListener: () => undefined } as unknown as MediaQueryList) : answer(query),
  );
};

/** The heading menu, opened from its button with the cursor on a plain line. */
async function headingMenu(select: (from: number) => void) {
  select(6);
  await userEvent.click(await screen.findByRole("button", { name: en["format.headingMenu"].replace("{current}", en["format.plain"]) }));
  return screen.getByRole("menu", { name: en["format.heading"] });
}

describe("R-3.6.50: shortcuts named on a desktop, not on a touch screen", () => {
  it("names each heading's shortcut in the heading menu on a desktop", async () => {
    const { select } = await openText("# T\n\ntitle\n");
    const item = within(await headingMenu(select)).getByRole("menuitemradio", { name: en["format.heading1"] });
    expect(item).toHaveAttribute("title", "Heading 1 (Ctrl+Alt+1)");
    expect(item).toHaveAttribute("aria-keyshortcuts", "Control+Alt+1");
  });

  it("names no shortcut on a touch screen, on the buttons or in the heading menu", async () => {
    touchScreen();
    const { button, select } = await openText("# T\n\ntitle\n");
    expect(button("format.bold")).toHaveAttribute("title", en["format.bold"]);
    expect(button("format.bold")).not.toHaveAttribute("aria-keyshortcuts");
    expect(button("format.bullets")).toHaveAttribute("title", en["format.bullets"]);
    const item = within(await headingMenu(select)).getByRole("menuitemradio", { name: en["format.heading1"] });
    expect(item).not.toHaveAttribute("title");
    expect(item).not.toHaveAttribute("aria-keyshortcuts");
  });
});

describe("R-3.6.50: the shortcuts", () => {
  it("formats with Mod+B, Mod+I, Mod+Alt+1/2/3 and Mod+Shift+8/7/9", async () => {
    const { editor, select, text, parsed } = await openText("word\n");
    const cases: [KeyboardEventInit, string, number?][] = [
      [{ key: "b", ctrlKey: true }, "**word**\n"],
      [{ key: "i", ctrlKey: true }, "*word*\n"],
      // Mod+K opens the "Link to…" picker now (R-3.6.50 as amended, R-3.6.98; decision
      // 2026-11-30-linking-is-made-friendlier-…): ./LinkPicker.test.tsx.
      [{ key: "1", ctrlKey: true, altKey: true }, "# word\n"],
      [{ key: "2", ctrlKey: true, altKey: true }, "## word\n"],
      [{ key: "3", ctrlKey: true, altKey: true }, "### word\n"],
      [{ key: "*", code: "Digit8", ctrlKey: true, shiftKey: true }, "- word\n", 56],
      [{ key: "&", code: "Digit7", ctrlKey: true, shiftKey: true }, "1. word\n", 55],
      [{ key: "(", code: "Digit9", ctrlKey: true, shiftKey: true }, "- [ ] word\n", 57],
    ];
    for (const [init, expected, physical] of cases) {
      act(() => {
        editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: "word\n" } });
      });
      await parsed();
      select(0, 4);
      key(editor, init, physical);
      await waitFor(() => {
        expect(text()).toBe(expected);
      });
    }
    // The heading shortcut again makes the line plain text.
    act(() => {
      editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: "### word\n" } });
    });
    await parsed();
    select(5);
    key(editor, { key: "3", ctrlKey: true, altKey: true });
    await waitFor(() => {
      expect(text()).toBe("word\n");
    });
  });

  it("puts a code block in with Mod+Alt+C, also where Alt makes the key another letter", async () => {
    // R-3.6.50. On macOS, Option+C types `ç`: the binding is found by the physical key (keyCode 67).
    const { editor, select, text, parsed } = await openText("\n");
    const cases: [KeyboardEventInit, number?][] = [
      [{ key: "c", code: "KeyC", ctrlKey: true, altKey: true }],
      [{ key: "ç", code: "KeyC", ctrlKey: true, altKey: true }, 67],
    ];
    for (const [init, physical] of cases) {
      act(() => {
        editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: "\n" } });
      });
      await parsed();
      select(0);
      key(editor, init, physical);
      await waitFor(() => {
        expect(text()).toBe("```\n\n```\n");
      });
      expect(editor.state.selection.main.head).toBe(4);
    }
  });

  it("formats text typed a moment ago, once the core has parsed it", async () => {
    const { editor, text } = await openText("\n");
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "new" }, selection: EditorSelection.range(0, 3) });
    });
    expect(freshModel(editor.state)).toBeNull();
    key(editor, { key: "b", ctrlKey: true });
    await waitFor(() => {
      expect(text()).toBe("**new**\n");
    });
  });
});

describe("R-3.6.49: styles appear on every edit, apart from the save's pause", () => {
  it("styles bold the moment its closing ** is typed, before anything is saved", async () => {
    const { editor, root, core } = await openText("# T\n\nx\n");
    const saves = core.applied.length;
    act(() => {
      editor.dispatch({ changes: { from: 6, insert: "**b*" }, selection: EditorSelection.cursor(10) });
    });
    await waitFor(() => {
      expect(freshModel(editor.state)).not.toBeNull();
    });
    expect(root.querySelector(".cm-strong")).toBeNull();
    act(() => {
      editor.dispatch({ changes: { from: 10, insert: "*" } });
    });
    await waitFor(() => {
      expect(root.querySelector(".cm-strong")?.textContent).toContain("b");
    });
    // Off its line, the delimiters are hidden.
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(0) });
    });
    expect(root.querySelector(".cm-strong")?.textContent).toBe("b");
    expect(core.applied.length).toBe(saves);
  });

  it("parses once more after a burst of edits, with the text as it is then", async () => {
    const { editor, core } = await openText("x\n");
    const parse = core.parseNote.bind(core);
    const parsedTexts: string[] = [];
    core.parseNote = (path, text) => {
      parsedTexts.push(text);
      return parse(path, text);
    };
    act(() => {
      for (const c of "*a*") editor.dispatch({ changes: { from: editor.state.doc.length - 1, insert: c } });
    });
    await waitFor(() => {
      expect(freshModel(editor.state)).not.toBeNull();
    });
    expect(parsedTexts.length).toBeLessThanOrEqual(2);
    expect(parsedTexts.at(-1)).toBe("x*a*\n");
  });
});

describe("R-3.6.51: Enter and Tab in lists", () => {
  it("continues a task typed a moment ago, keeping what is typed after Enter", async () => {
    const { editor, text } = await openText("\n");
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "- [ ] task" }, selection: EditorSelection.cursor(10) });
    });
    expect(freshModel(editor.state)).toBeNull();
    key(editor, { key: "Enter" });
    act(() => {
      editor.dispatch({ changes: { from: editor.state.selection.main.head, insert: "next" }, selection: EditorSelection.cursor(editor.state.selection.main.head + 4) });
    });
    await waitFor(() => {
      expect(text()).toBe("- [ ] task\n- [ ] next\n");
    });
  });

  it("puts the cursor after the new marker when Enter was pressed before the parse came", async () => {
    const { editor, text } = await openText("\n");
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "1. one" }, selection: EditorSelection.cursor(6) });
    });
    key(editor, { key: "Enter" });
    await waitFor(() => {
      expect(text()).toBe("1. one\n2. \n");
    });
    expect(editor.state.selection.main.head).toBe(10);
  });

  it("ends a list on an empty item and leaves a plain line break off lists", async () => {
    const { editor, text, parsed, select } = await openText("- a\n- \nplain\n");
    select(6);
    key(editor, { key: "Enter" });
    expect(text()).toBe("- a\n\nplain\n");
    await parsed();
    select(text().length - 1);
    key(editor, { key: "Enter" });
    expect(text()).toBe("- a\n\nplain\n\n");
  });

  it("indents with Tab and outdents with Shift+Tab", async () => {
    const { editor, text, parsed, select } = await openText("- a\n- b\n");
    select(7);
    key(editor, { key: "Tab" });
    expect(text()).toBe("- a\n  - b\n");
    await parsed();
    select(9);
    key(editor, { key: "Tab", shiftKey: true });
    expect(text()).toBe("- a\n- b\n");
  });
});
