// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.136 through the note editor (docs/proposals/list-to-tasks.md §3.2, §3.3, §5): the tip on
// the anchored popover beside a selected list, which keeps the text's focus, is announced, and
// makes the items tasks on a click, saying so; and "Make into tasks" in the one field, unavailable
// with why until the selection takes in a list item.
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { EditorSelection } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import type { NotePath } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import type { Locale } from "../../i18n/locales";
import { loadMessages } from "../../i18n/messages";
import { openNoteWithText } from "../../test/editor";
import { present } from "../../test/render";
import { contextCommands } from "../contextCommands";
import { tipShortcut, tipShortcutWords } from "./MakeTasksTip";

const PATH = "notes/Meeting.md" as NotePath;
const TEXT = "# Meeting\n\n- book room\n  - ask Anna\n- send notes\n\nThanks.\n";

async function openList() {
  const { editor, live } = await openNoteWithText(PATH, TEXT);
  // jsdom lays nothing out: a position's box is made up, as a browser would measure it.
  vi.spyOn(editor, "coordsAtPos").mockImplementation((pos) => ({ left: pos, right: pos + 1, top: 10, bottom: 20 }));
  const command = () => contextCommands().find((c) => c.id === "make-into-tasks");
  return { editor, live, command };
}

/** Selects the whole list in the focused text, and waits for the tip beside it. */
async function selectList(editor: EditorView): Promise<HTMLElement> {
  act(() => {
    editor.focus();
    editor.dispatch({ selection: EditorSelection.range(TEXT.indexOf("- book"), TEXT.indexOf("send notes") + 4) });
  });
  return screen.findByRole("dialog", { name: en["listTasks.command"] }, { timeout: 2000 });
}

describe("R-3.6.136: Make into tasks in the note editor", () => {
  it("shows the tip beside a selected list without taking the focus, says so, and a click makes the items tasks", async () => {
    const { editor, live } = await openList();
    const tip = await selectList(editor);
    expect(editor.hasFocus).toBe(true);
    const button = screen.getByRole("button", { name: /Make into tasks \(3\)/u });
    expect(tip).toContainElement(button);
    expect(button).toHaveAttribute("aria-keyshortcuts", "Alt+Enter");
    expect(live().textContent.trim()).toBe(en["listTasks.available"].replace("{shortcut}", "Alt+Enter"));
    fireEvent.mouseDown(button);
    fireEvent.click(button);
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("# Meeting\n\n- [ ] book room\n  - [ ] ask Anna\n- [ ] send notes\n\nThanks.\n");
    });
    expect(screen.queryByRole("dialog", { name: en["listTasks.command"] })).toBeNull();
    expect(live().textContent.trim()).toBe("Made 3 tasks");
  });

  it("announces the tip once as it comes, not again as it follows a scroll", async () => {
    const { editor, live } = await openList();
    const tip = await selectList(editor);
    const said = live().textContent;
    expect(said.trim()).toBe(en["listTasks.available"].replace("{shortcut}", "Alt+Enter"));
    const placed = tip.style.cssText;
    vi.spyOn(editor, "coordsAtPos").mockImplementation((pos) => ({ left: pos + 7, right: pos + 8, top: 30, bottom: 40 }));
    // One scroll at a time: a repeat would toggle the live region's marker (two would toggle it back).
    for (let n = 0; n < 2; n += 1) {
      act(() => {
        window.dispatchEvent(new Event("scroll"));
      });
      // It follows the selection, and the live region is as it was (no repeat of the announcement).
      expect(screen.getByRole("dialog", { name: en["listTasks.command"] }).style.cssText).not.toBe(placed);
      expect(live().textContent).toBe(said);
    }
  });

  it("offers Make into tasks in the one field: unavailable with why off a list, and on the selection's items", async () => {
    const { editor, command } = await openList();
    await waitFor(() => {
      expect(command()?.disabled).toBe(en["listTasks.noList"]);
    });
    act(() => {
      editor.dispatch({ selection: EditorSelection.range(TEXT.indexOf("book"), TEXT.indexOf("book") + 4) });
    });
    await waitFor(() => {
      expect(command()?.disabled).toBeUndefined();
    });
    expect(command()?.label).toBe(en["listTasks.command"]);
    act(() => {
      present(command()).run();
    });
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("# Meeting\n\n- [ ] book room\n  - [ ] ask Anna\n- send notes\n\nThanks.\n");
    });
    // The selection stays on the same text.
    expect(editor.state.sliceDoc(editor.state.selection.main.from, editor.state.selection.main.to)).toBe("book");
  });

  it("names Alt+Enter in the language's key names, and as Option+Return on macOS", () => {
    const t = (key: keyof typeof en) => en[key];
    expect(tipShortcut(t, "other")).toBe("Alt+Enter");
    expect(tipShortcut(t, "mac")).toBe("⌥↩");
    expect(tipShortcutWords(t, "other")).toBe("Alt+Enter");
    // Option+Return, Apple's name, not Option+Enter: docs/proposals/list-to-tasks.md §Q-a (review
    // question app-ui-core#1, assumed 2026-12-02, not confirmed).
    expect(tipShortcutWords(t, "mac")).toBe("Option+Return");
  });

  it("names the Mac keys as Apple's own keyboard pages do in each language", async () => {
    // support.apple.com/<locale>/102650 ("Mac keyboard shortcuts"), its modifier-key symbol table.
    const apple: Record<Locale, string> = {
      "en-US": "Option+Return",
      "en-GB": "Option+Return",
      "de-DE": "Wahltaste+Zeilenschalter",
      "de-CH": "Wahltaste+Zeilenschalter",
      "fr-FR": "Option+Retour",
      "it-IT": "Opzione+Invio",
      "es-ES": "Opción+Retorno",
      "nl-NL": "Option+Return",
      sv: "Alternativ+Retur",
      da: "Alternativ+Retur",
      nb: "Tilvalg+Retur",
      fi: "Optio+Rivinvaihtonäppäin",
    };
    for (const [locale, words] of Object.entries(apple) as [Locale, string][]) {
      const messages = await loadMessages(locale);
      expect(tipShortcutWords((key) => messages[key], "mac"), locale).toBe(words);
    }
  });
});
