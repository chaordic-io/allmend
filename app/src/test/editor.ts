// The open note's editor in a component test: its shadow root and CodeMirror view, once the core
// has parsed its text (R-3.6.49).
import { waitFor } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { expect } from "vitest";
import { freshModel } from "../shell/editor/editorFormat";
import { present } from "./render";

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
