// SPDX-License-Identifier: AGPL-3.0-or-later
// A live-preview editor for tests of what the preview draws: the cursor where asked (the end by
// default), the core's parse of the text (./coreParse.ts) given to it again after every change,
// as the note editor does. Each one goes into `views`, which the test destroys after it.
import { EditorSelection, EditorState, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { livePreview, setSpecs, type LivePreviewHooks } from "../shell/editor/livePreview";
import { buildSpecs } from "../shell/editor/specs";
import { coreParse } from "./coreParse";
import { NO_HOOKS } from "./previewHooks";

/** `extra`: more extensions, after the live preview's. */
export function liveEditor(views: EditorView[], text: string, cursor = text.length, hooks: LivePreviewHooks = NO_HOOKS, extra: Extension = []): EditorView {
  const parent = document.createElement("div");
  document.body.append(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({ doc: text, selection: EditorSelection.cursor(cursor), extensions: [livePreview(hooks, buildSpecs(coreParse("a.md", text), text)), extra] }),
    dispatchTransactions: (trs, v) => {
      v.update(trs);
      if (trs.some((tr) => tr.docChanged)) {
        const next = v.state.doc.toString();
        v.dispatch({ effects: setSpecs.of(buildSpecs(coreParse("a.md", next), next)) });
      }
    },
  });
  views.push(view);
  return view;
}
