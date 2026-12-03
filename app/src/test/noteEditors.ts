// SPDX-License-Identifier: AGPL-3.0-or-later
// The note editors on the page, for tests of what happens to them as panes and tabs change.
import { waitFor } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { present } from "./render";

/** The note editors' views on the page (each in its host's shadow root), in order, once `count` are made. */
export async function noteEditors(count: number): Promise<EditorView[]> {
  return waitFor(
    () => {
      const found = [...document.querySelectorAll<HTMLElement>(".note__editor")]
        .map((host) => host.shadowRoot?.querySelector<HTMLElement>(".cm-editor") ?? null)
        .filter((el): el is HTMLElement => el !== null)
        .map((el) => present(EditorView.findFromDOM(el)));
      if (found.length !== count) throw new Error(`${String(found.length)} editors`);
      return found;
    },
    { timeout: 3000 },
  );
}
