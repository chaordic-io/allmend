// SPDX-License-Identifier: AGPL-3.0-or-later
// Editor states written as marked text for the editing commands' tests: `‸` marks the cursor,
// `«…»` a selection; the parse model is the real core's parse of the text (./coreParse.ts).
import { EditorSelection, EditorState, type TransactionSpec } from "@codemirror/state";
import { ParseModel } from "../shell/editor/formatting";
import { coreParse } from "./coreParse";

/** The state `marked` describes. */
export function at(marked: string): EditorState {
  const cursor = marked.indexOf("‸");
  if (cursor !== -1) return EditorState.create({ doc: marked.replace("‸", ""), selection: EditorSelection.cursor(cursor) });
  const from = marked.indexOf("«");
  const to = marked.indexOf("»") - 1;
  return EditorState.create({ doc: marked.replace("«", "").replace("»", ""), selection: EditorSelection.range(from, to) });
}

/** The core's parse of the state's text, as the editing commands read it. */
export const model = (state: EditorState) => new ParseModel(coreParse("a.md", state.doc.toString()), state);

/** The text after the edit, with the cursor (or selection) marked; `(default)` for null (the key does what it did). */
export function after(state: EditorState, spec: TransactionSpec | null): string {
  if (spec === null) return "(default)";
  const next = state.update(spec).state;
  const { from, to } = next.selection.main;
  const text = next.doc.toString();
  return from === to ? `${text.slice(0, from)}‸${text.slice(from)}` : `${text.slice(0, from)}«${text.slice(from, to)}»${text.slice(to)}`;
}
