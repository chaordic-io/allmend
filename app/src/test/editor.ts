// SPDX-License-Identifier: AGPL-3.0-or-later
// The open note's editor in a component test: its shadow root and CodeMirror view, once the core
// has parsed its text (R-3.6.49).
import { act, waitFor } from "@testing-library/react";
import { acceptCompletion } from "@codemirror/autocomplete";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { expect } from "vitest";
import type { NotePath } from "../core/types";
import { freshModel } from "../shell/editor/editorFormat";
import { coreParse } from "./coreParse";
import { createDemoCore } from "./demoData";
import { present, renderApp } from "./render";

export async function openedEditor(): Promise<{ readonly root: ShadowRoot; readonly editor: EditorView }> {
  const root = await waitFor(
    () => {
      const shadow = document.querySelector<HTMLElement>(".note__editor")?.shadowRoot;
      const mounted = shadow?.querySelector(".cm-editor") ?? null;
      if (shadow === undefined || shadow === null || mounted === null) throw new Error("editor not ready");
      return shadow;
    },
    { timeout: 3000 },
  );
  const editor = present(EditorView.findFromDOM(present(root.querySelector<HTMLElement>(".cm-editor"))));
  await waitFor(() => {
    expect(freshModel(editor.state)).not.toBeNull();
  });
  return { root, editor };
}

/**
 * The app on the demo vault with the note at `path` holding `text` (as the real core parses it),
 * opened in the editor; and the note's polite live region, where its announcements go.
 */
export async function openNoteWithText(path: NotePath, text: string) {
  const core = createDemoCore({ conflicts: false });
  core.data.notes[path] = { text, parsed: coreParse(path, text), hash: `h-${path}` };
  window.location.hash = `#/notes/${encodeURIComponent(path).replace("%2F", "/")}`;
  renderApp({ core });
  const opened = await openedEditor();
  const live = () => present([...document.querySelectorAll<HTMLElement>(".note [role='status']")].at(-1));
  return { core, ...opened, live };
}

/** Types `text` at the end of the note, on a new line unless `newLine` is false, as typing does (so the "/" menu can open, R-3.6.99). */
export function typeAtEnd(editor: EditorView, text: string, newLine = true): void {
  for (const ch of `${newLine ? "\n" : ""}${text}`) {
    act(() => {
      const end = editor.state.doc.length;
      editor.dispatch({ changes: { from: end, insert: ch }, selection: EditorSelection.cursor(end + 1), userEvent: "input.type" });
    });
  }
}

/** Picks the menu's selected item, once CodeMirror takes a pick (75 ms after the list shows, its `interactionDelay`). */
export async function acceptPick(editor: EditorView): Promise<void> {
  await act(() => new Promise((resolve) => setTimeout(resolve, 100)));
  // Async: what the pick starts (a dialog's load) lands inside act.
  await act(async () => {
    expect(acceptCompletion(editor)).toBe(true);
    await Promise.resolve();
  });
}

/** The labels of the editor's open menu (the "/" menu, R-3.6.99), in order. */
export const menuLabels = (root: ShadowRoot): (string | null)[] => [...root.querySelectorAll(".cm-completionLabel")].map((l) => l.textContent);
