// SPDX-License-Identifier: AGPL-3.0-or-later
// The open note's editor in a component test: its shadow root and CodeMirror view, once the core
// has parsed its text (R-3.6.49).
import { waitFor } from "@testing-library/react";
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
