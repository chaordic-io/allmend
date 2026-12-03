// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { undo } from "@codemirror/commands";
import { getSearchQuery, openSearchPanel, SearchQuery, searchPanelOpen } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import type { MessageKey } from "../../i18n/messages";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { openedEditor } from "../../test/editor";
import { present, renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { countMatches, FIND_PHRASES, findInNote, findLabels, MAX_COUNTED, openFindFromPage } from "./findPanel";
import { SAVE_DELAY_MS } from "./NoteEditor";

const NOTE_HASH = "#/notes/projects/Website%20relaunch/index.md";

async function openNote(languages = ["en-US"]) {
  window.location.hash = NOTE_HASH;
  const core = createDemoCore();
  const view = renderApp({ core, languages });
  const { root, editor } = await openedEditor();
  // The note's query block loads its tasks in a React root of its own: let it finish in act.
  await settle();
  return { ...view, core, root, editor };
}

const bar = (root: ShadowRoot) => root.querySelector<HTMLElement>(".find-bar");
const field = (root: ShadowRoot, name: string) => present(root.querySelector<HTMLInputElement>(`.find-bar input[name='${name}']`));
const button = (root: ShadowRoot, name: string) => present(root.querySelector<HTMLButtonElement>(`.find-bar button[name='${name}']`));

function type(input: HTMLInputElement, value: string) {
  act(() => {
    input.value = value;
    fireEvent.input(input);
  });
}

/** Opens the note's find bar with Mod+F in the text and types `text` in its field. */
async function searchNote(text: string) {
  const opened = await openNote();
  fireEvent.keyDown(opened.editor.contentDOM, { key: "f", code: "KeyF", ctrlKey: true });
  type(field(opened.root, "search"), text);
  return { ...opened, count: present(opened.root.querySelector(".find-bar__count")) };
}

describe("R-3.6.56: find in the open note", () => {
  it("opens with Mod+F in the text, above it, its labels from the catalogue (German here)", async () => {
    const { root, editor } = await openNote(["de-DE"]);
    await waitFor(() => {
      expect(document.documentElement.lang).toBe("de-DE");
    });
    expect(bar(root)).toBeNull();
    fireEvent.keyDown(editor.contentDOM, { key: "f", code: "KeyF", ctrlKey: true });
    const panel = present(bar(root));
    expect(searchPanelOpen(editor.state)).toBe(true);
    expect(panel.closest(".cm-panels-top")).not.toBeNull();
    expect(field(root, "search")).toHaveAttribute("aria-label", de["find.find"]);
    expect(field(root, "replace")).toHaveAttribute("aria-label", de["find.replace"]);
    expect(button(root, "next")).toHaveTextContent(de["find.next"]);
    expect(button(root, "prev")).toHaveTextContent(de["find.previous"]);
    expect(button(root, "replace")).toHaveTextContent(de["find.replaceOne"]);
    expect(button(root, "replaceAll")).toHaveTextContent(de["find.replaceAll"]);
    expect(button(root, "close")).toHaveAttribute("aria-label", de["find.close"]);
    expect(panel).toHaveTextContent(de["find.matchCase"]);
    expect(panel).toHaveTextContent(de["find.byWord"]);
    // CodeMirror's own announcements read the same catalogue.
    expect(editor.state.phrase("replaced $ matches", 3)).toBe(de["find.replacedMatches"].replace("$", "3"));
    expect(editor.state.phrase("current match")).toBe(de["find.currentMatch"]);
  });

  it("counts the matches and says which one is selected; Enter goes to the next", async () => {
    const { root, editor, count } = await searchNote("landing page");
    expect(count).toHaveTextContent("2 matches");
    fireEvent.keyDown(field(root, "search"), { key: "Enter" });
    expect(count).toHaveTextContent("1 of 2");
    fireEvent.click(button(root, "next"));
    expect(count).toHaveTextContent("2 of 2");
    fireEvent.click(button(root, "prev"));
    expect(count).toHaveTextContent("1 of 2");
    // Match case: the note writes "Landing page".
    act(() => {
      field(root, "case").click();
    });
    expect(getSearchQuery(editor.state).caseSensitive).toBe(true);
    expect(count).toHaveTextContent("No matches");
  });

  it("Shift+Enter goes to the previous match, F3 and Mod+G move too, Shift with them back", async () => {
    const { root, editor, count } = await searchNote("landing page");
    fireEvent.keyDown(field(root, "search"), { key: "Enter" });
    fireEvent.keyDown(field(root, "search"), { key: "Enter" });
    expect(count).toHaveTextContent("2 of 2");
    fireEvent.keyDown(field(root, "search"), { key: "Enter", shiftKey: true });
    expect(count).toHaveTextContent("1 of 2");
    editor.focus();
    fireEvent.keyDown(editor.contentDOM, { key: "F3", code: "F3" });
    expect(count).toHaveTextContent("2 of 2");
    fireEvent.keyDown(editor.contentDOM, { key: "F3", code: "F3", shiftKey: true });
    expect(count).toHaveTextContent("1 of 2");
    fireEvent.keyDown(editor.contentDOM, { key: "g", code: "KeyG", ctrlKey: true });
    expect(count).toHaveTextContent("2 of 2");
    // CodeMirror reads a shifted letter by its key code, which browsers send and jsdom leaves out.
    fireEvent.keyDown(editor.contentDOM, { key: "G", code: "KeyG", keyCode: 71, ctrlKey: true, shiftKey: true });
    expect(count).toHaveTextContent("1 of 2");
  });

  it("Whole word finds only whole words", async () => {
    const { root, editor, count } = await searchNote("land");
    expect(count).not.toHaveTextContent("No matches");
    act(() => {
      field(root, "word").click();
    });
    expect(getSearchQuery(editor.state).wholeWord).toBe(true);
    // The note has "Landing", never "land" on its own.
    expect(count).toHaveTextContent("No matches");
  });

  it("replace all is an ordinary edit: undone with the editor's undo, saved like typing", async () => {
    const { root, editor, core } = await openNote();
    const before = editor.state.doc.toString();
    fireEvent.keyDown(editor.contentDOM, { key: "f", code: "KeyF", ctrlKey: true });
    type(field(root, "search"), "Landing page");
    type(field(root, "replace"), "Start page");
    fireEvent.click(button(root, "replaceAll"));
    await settle();
    const after = editor.state.doc.toString();
    expect(after).toBe(before.replaceAll("Landing page", "Start page"));
    await waitFor(
      () => {
        expect(core.applied.at(-1)?.ops[0]).toMatchObject({ kind: "write_note", text: after });
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    act(() => {
      undo(editor);
    });
    await settle();
    expect(editor.state.doc.toString()).toBe(before);
  });

  it("finds and writes backslashes as typed, never as escapes (R-3.6.56)", async () => {
    // Regression (review question app-ui-editor#2): CodeMirror read \n, \t and \\ as escapes,
    // so replacing with a Windows path wrote a tab and a line break into the note.
    const { root, editor } = await openNote();
    const before = editor.state.doc.toString();
    fireEvent.keyDown(editor.contentDOM, { key: "f", code: "KeyF", ctrlKey: true });
    type(field(root, "search"), "Landing page");
    type(field(root, "replace"), "C:\\temp\\new");
    fireEvent.click(button(root, "replaceAll"));
    await settle();
    const after = editor.state.doc.toString();
    expect(after).toBe(before.replaceAll("Landing page", "C:\\temp\\new"));
    expect(after).not.toMatch(/\t|C:\n/);
    // And a typed backslash is searched for as itself.
    type(field(root, "search"), "C:\\temp");
    expect(getSearchQuery(editor.state).search).toBe("C:\\temp");
    expect(getSearchQuery(editor.state).literal).toBe(true);
  });

  it("replace replaces the selected match and moves to the next", async () => {
    const { root, editor } = await openNote();
    fireEvent.keyDown(editor.contentDOM, { key: "f", code: "KeyF", ctrlKey: true });
    type(field(root, "search"), "Landing page");
    type(field(root, "replace"), "Home");
    fireEvent.keyDown(field(root, "search"), { key: "Enter" });
    fireEvent.keyDown(field(root, "replace"), { key: "Enter" });
    await settle();
    const text = editor.state.doc.toString();
    expect(text.split("Home").length - 1).toBe(1);
    expect(text.split("Landing page").length - 1).toBe(1);
  });

  it("Mod+F elsewhere on the note's page opens it too; in a dialog, and Escape closes it", async () => {
    const { root, editor } = await openNote();
    fireEvent.keyDown(document.body, { key: "f", code: "KeyF", ctrlKey: true });
    expect(searchPanelOpen(editor.state)).toBe(true);
    fireEvent.keyDown(field(root, "search"), { key: "Escape" });
    expect(searchPanelOpen(editor.state)).toBe(false);
    // With Shift it is the search page's chord (R-3.6.55), never the note's find.
    fireEvent.keyDown(document.body, { key: "F", code: "KeyF", ctrlKey: true, shiftKey: true });
    expect(searchPanelOpen(editor.state)).toBe(false);
    expect(await screen.findByRole("heading", { level: 1, name: en["search.title"] })).toBeInTheDocument();
  });

  it("reads the chord as the app's other shortcuts do: the letter, the physical key only for a non-Latin one", async () => {
    const { editor } = await openNote();
    // Dvorak's U and Colemak's T sit where F is: they are not F.
    fireEvent.keyDown(document.body, { key: "u", code: "KeyF", ctrlKey: true });
    fireEvent.keyDown(document.body, { key: "t", code: "KeyF", ctrlKey: true });
    expect(searchPanelOpen(editor.state)).toBe(false);
    // A Russian layout's F key types "а": the physical key decides.
    fireEvent.keyDown(document.body, { key: "а", code: "KeyF", ctrlKey: true });
    expect(searchPanelOpen(editor.state)).toBe(true);
  });

  it("is Cmd+F on macOS, Ctrl+F elsewhere", async () => {
    const { editor } = await openNote();
    const press = (init: KeyboardEventInit, mac: boolean) => openFindFromPage(new KeyboardEvent("keydown", { key: "f", code: "KeyF", ...init }), editor, mac);
    expect(press({ ctrlKey: true }, true)).toBe(false);
    expect(press({ metaKey: true }, false)).toBe(false);
    expect(searchPanelOpen(editor.state)).toBe(false);
    act(() => {
      expect(press({ metaKey: true }, true)).toBe(true);
    });
    expect(searchPanelOpen(editor.state)).toBe(true);
  });

  it("is not taken from inside a dialog", async () => {
    const { editor } = await openNote();
    fireEvent.keyDown(document.body, { key: "k", code: "KeyK", ctrlKey: true });
    const dialog = await screen.findByRole("dialog");
    fireEvent.keyDown(present(dialog.querySelector("input")), { key: "f", code: "KeyF", ctrlKey: true });
    expect(searchPanelOpen(editor.state)).toBe(false);
  });
});

describe("R-3.6.56: the find bar's words and count", () => {
  it("has no replace row in a read-only note", () => {
    const t = (key: MessageKey) => key;
    const view = new EditorView({ state: EditorState.create({ doc: "ab", extensions: [EditorState.readOnly.of(true), findInNote(findLabels(t))] }), parent: document.body });
    try {
      openSearchPanel(view);
      const panel = present(view.dom.querySelector(".find-bar"));
      expect(panel.querySelector("input[name='search']")).not.toBeNull();
      expect(panel.querySelector("input[name='replace']")).toBeNull();
      expect(panel.querySelector("button[name='replaceAll']")).toBeNull();
    } finally {
      view.destroy();
    }
  });

  it("has a catalogue key for every phrase, in every language", () => {
    const t = (key: MessageKey, values?: Record<string, string | number>) => `${key}${values === undefined ? "" : JSON.stringify(values)}`;
    const labels = findLabels(t);
    for (const phrase of FIND_PHRASES) expect(labels.phrases[phrase]).toMatch(/^find\./);
    expect(new Set(Object.values(labels.phrases)).size).toBe(FIND_PHRASES.length);
    expect(labels.count(null, 3, false)).toBe('find.count{"total":3}');
    expect(labels.count(2, 3, false)).toBe('find.countAt{"current":2,"total":3}');
    expect(labels.count(null, 1000, true)).toBe('find.countMany{"total":1000}');
    expect(labels.count(4, 1000, true)).toBe('find.countAtMany{"current":4,"total":1000}');
  });

  // Regression: the words were read once, when the editor was made, so a note opened before the
  // language's catalogue had loaded kept an English find bar (R-3.6.5).
  it("reads its words when the bar is shown, so a language loaded after the editor was made applies", () => {
    let catalogue: Readonly<Record<string, string>> = en;
    const labels = findLabels((key) => catalogue[key] ?? key);
    catalogue = de;
    expect(labels.phrases.Find).toBe(de["find.find"]);
    expect(EditorState.create({ extensions: EditorState.phrases.of(labels.phrases) }).phrase("Find")).toBe(de["find.find"]);
  });

  it("counts matches, the selected one's number, and stops at the limit", () => {
    const state = EditorState.create({ doc: "ab ab ab", selection: { anchor: 3, head: 5 } });
    expect(countMatches(state, new SearchQuery({ search: "ab" }))).toEqual({ current: 2, total: 3, more: false });
    expect(countMatches(state, new SearchQuery({ search: "" }))).toEqual({ current: null, total: 0, more: false });
    expect(countMatches(state, new SearchQuery({ search: "zz" }))).toEqual({ current: null, total: 0, more: false });
    const many = EditorState.create({ doc: "x".repeat(MAX_COUNTED + 5) });
    expect(countMatches(many, new SearchQuery({ search: "x" }))).toEqual({ current: null, total: MAX_COUNTED, more: true });
  });
});
