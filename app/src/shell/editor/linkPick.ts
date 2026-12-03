// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's side of "Link to…" (R-3.6.98): what Mod+K or the Link button asks the picker for
// (the selection, or the link it is on, and whether it is in a table's cell), and putting the
// core's link text in place of it as one edit (one undo step).
import { EditorSelection, type EditorState, type Text, type TransactionSpec } from "@codemirror/state";
import type { ParsedNote } from "../../core/types";
import { selectedLink, type ParseModel } from "./formatting";

export interface LinkRequest {
  /** The range the link replaces: the selection, or the link the selection is on. */
  readonly from: number;
  readonly to: number;
  /** The text there when the picker opened, so the link goes in only where it still is. */
  readonly original: string;
  /** The link's text: the selected text, or the link's own text when changing one ("" for none). */
  readonly text: string;
  /** The selection is on a link: "Change link…" and "Remove link". */
  readonly onLink: boolean;
  /** In a drawn table cell no text is written (R-3.6.65, R-3.6.98). */
  readonly inTableCell: boolean;
}

/** The text each request was made on: an empty range is kept only while that text is unchanged. */
const requestDocs = new WeakMap<LinkRequest, Text>();

/** What the picker is asked for at the editor's selection, from the core's parse of its text. */
export function linkRequest(state: EditorState, model: ParseModel, parsed: ParsedNote): LinkRequest {
  const request = requestAt(state, model, parsed);
  requestDocs.set(request, state.doc);
  return request;
}

function requestAt(state: EditorState, model: ParseModel, parsed: ParsedNote): LinkRequest {
  const { from, to } = state.selection.main;
  const link = selectedLink(state, model);
  const line = state.doc.lineAt(from).number;
  const inTableCell = (parsed.blocks ?? []).some((block) => block.table?.rows.some((row) => row.line === line) === true);
  if (link !== undefined) return { from: link.from, to: link.to, original: state.sliceDoc(link.from, link.to), text: link.text, onLink: true, inTableCell };
  const text = state.sliceDoc(from, to);
  return { from, to, original: text, text, onLink: false, inTableCell };
}

/**
 * `link` in place of what the picker was asked for, the cursor after it. Should that text have
 * changed meanwhile (an outside change merged in), the link goes in at the selection instead,
 * which the editor has moved with the change, never over other text. An empty range (a bare
 * cursor) holds no text to check, so it is kept only while the editor's text is unchanged.
 */
export function linkInsertSpec(state: EditorState, request: LinkRequest, link: string): TransactionSpec {
  const unchanged = requestDocs.get(request) === state.doc;
  const kept = unchanged || (request.from < request.to && request.to <= state.doc.length && state.sliceDoc(request.from, request.to) === request.original);
  const { from, to } = kept ? request : state.selection.main;
  return { changes: { from, to, insert: link }, selection: EditorSelection.cursor(from + link.length), userEvent: "input.link", scrollIntoView: true };
}
