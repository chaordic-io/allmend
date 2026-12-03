// SPDX-License-Identifier: AGPL-3.0-or-later
// The "/" menu (R-3.6.99; docs/proposals/friendlier-linking.md §3.5): where a typed "/" opens it,
// which items match what follows it, and the one edit of its own (a diagram's fence). Every other
// item is an existing action (the toolbar's formats, the "Link to…" picker, `[[@`, the date
// picker), run by the editor. Prose with a "/" types as before: the menu only offers.
import { EditorSelection, type EditorState, type TransactionSpec } from "@codemirror/state";
import { OffsetMap } from "../../core/spans";
import { asEditorText } from "./sharedNote";
import type { ParsedNote, Span } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { matchesWords } from "../commands";

export type SlashId = "link" | "taskLink" | "task" | "heading1" | "heading2" | "heading3" | "bullets" | "numbers" | "quote" | "code" | "diagram" | "math" | "table" | "date" | "template";

/** The items in order, each with its name and its per-locale keywords (R-3.6.99; no locale branches, E4). */
export const SLASH_ITEMS: readonly { readonly id: SlashId; readonly name: MessageKey; readonly keywords: MessageKey }[] = [
  { id: "link", name: "slash.link", keywords: "slash.link.keywords" },
  { id: "taskLink", name: "slash.taskLink", keywords: "slash.taskLink.keywords" },
  { id: "task", name: "format.task", keywords: "slash.task.keywords" },
  { id: "heading1", name: "format.heading1", keywords: "slash.heading1.keywords" },
  { id: "heading2", name: "format.heading2", keywords: "slash.heading2.keywords" },
  { id: "heading3", name: "format.heading3", keywords: "slash.heading3.keywords" },
  { id: "bullets", name: "format.bullets", keywords: "slash.bullets.keywords" },
  { id: "numbers", name: "format.numbers", keywords: "slash.numbers.keywords" },
  { id: "quote", name: "format.quote", keywords: "slash.quote.keywords" },
  { id: "code", name: "format.codeBlock", keywords: "slash.code.keywords" },
  { id: "diagram", name: "slash.diagram", keywords: "slash.diagram.keywords" },
  { id: "math", name: "slash.math", keywords: "slash.math.keywords" },
  { id: "table", name: "slash.table", keywords: "slash.table.keywords" },
  { id: "date", name: "slash.date", keywords: "slash.date.keywords" },
  // Last, so the items before keep their places (R-3.6.104).
  { id: "template", name: "slash.template", keywords: "slash.template.keywords" },
];

/**
 * Whether a "/" after `before` (its line's text up to it) can open the menu: at the line's start,
 * after indentation or quote markers, or after a space or tab (a list or task marker ends in one).
 * Never mid-word (`and/or`, `1/2`) or in an address (`https://`, `a.org/b`).
 */
export function slashStarts(before: string): boolean {
  return /^[ \t>]*$/u.test(before) || /[ \t]$/u.test(before);
}

/**
 * Whether the "/" at `pos` (UTF-16, in `text` as the core parsed it) is in code, frontmatter or a
 * link, where it is text (R-3.6.99): read from the core's parse, never from the markdown here.
 */
export function slashBlocked(parsed: ParsedNote, text: string, pos: number): boolean {
  const map = new OffsetMap(text);
  const covers = (span: Span) => {
    const { from, to } = map.range(span);
    return from <= pos && pos < to;
  };
  if (parsed.frontmatter !== null && covers(parsed.frontmatter.span)) return true;
  if (parsed.code_blocks.some((block) => covers(block.span))) return true;
  if ((parsed.inline_styles ?? []).some((style) => style.kind === "code" && covers(style.span))) return true;
  return parsed.links.some((link) => covers(link.span));
}

/** The items whose name or keywords hold every word of `filter`, ignoring case and accents, in order. */
export function slashMatches(filter: string, say: (key: MessageKey) => string, locale: string): readonly (typeof SLASH_ITEMS)[number][] {
  return SLASH_ITEMS.filter((item) => matchesWords(`${say(item.name)} ${say(item.keywords)}`, filter, locale));
}

/** `block` at the cursor's line, the cursor at `inside` in it: on a blank line in its place, else on a line after it. */
function insertBlock(state: EditorState, block: string, inside: number): TransactionSpec {
  const line = state.doc.lineAt(state.selection.main.head);
  if (line.text.trim() === "") return { changes: { from: line.from, to: line.to, insert: block }, selection: EditorSelection.cursor(line.from + inside) };
  return { changes: { from: line.to, insert: `\n${block}` }, selection: EditorSelection.cursor(line.to + 1 + inside) };
}

/** A Mermaid fence (R-3.6.53) at the cursor's line, the cursor inside it: on a blank line in its place, else after it. */
export function insertDiagram(state: EditorState): TransactionSpec {
  return insertBlock(state, "```mermaid\n\n```", 11);
}

/** A display formula's `$$` lines (R-3.6.102), the cursor on the empty line between them: on a blank line in its place, else after it. */
export function insertMath(state: EditorState): TransactionSpec {
  return insertBlock(state, "$$\n\n$$", 3);
}

/**
 * A template's text (`templateText`, R-3.10.39) inserted at `at` as one edit (R-3.6.104), the
 * cursor where its `{{cursor}}` was (`cursor`, a UTF-8 byte offset into `text`), or after the text.
 * A template keeps its file's line breaks; the editor holds each as `\n` (`asEditorText`), so the
 * cursor moves back by the `\r` of each CRLF before it.
 */
export function insertTemplate(state: EditorState, at: number, text: string, cursor: number | null): TransactionSpec {
  const from = Math.min(Math.max(at, 0), state.doc.length);
  const unit = cursor === null ? text.length : new OffsetMap(text).toUnit(cursor);
  const crlfBefore = text.slice(0, unit).match(/\r\n/g)?.length ?? 0;
  // A cursor between a CRLF's `\r` and `\n` is at that line break.
  const splitPair = unit > 0 && text[unit - 1] === "\r" && text[unit] === "\n" ? 1 : 0;
  const insert = asEditorText(text);
  return { changes: { from, insert }, selection: EditorSelection.cursor(from + unit - crlfBefore - splitPair) };
}
