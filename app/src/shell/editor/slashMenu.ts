// SPDX-License-Identifier: AGPL-3.0-or-later
// The "/" menu (R-3.6.99; docs/proposals/friendlier-linking.md §3.5): where a typed "/" opens it,
// which items match what follows it, and the one edit of its own (a diagram's fence). Every other
// item is an existing action (the toolbar's formats, the "Link to…" picker, `[[@`, the date
// picker), run by the editor. Prose with a "/" types as before: the menu only offers. In a
// procedure note it also offers Decision, Section and Input (R-3.10.53), whose text the core writes.
import { isolateHistory } from "@codemirror/commands";
import { EditorSelection, Transaction, type EditorState, type TransactionSpec } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { OffsetMap } from "../../core/spans";
import { asEditorText } from "./sharedNote";
import type { ParsedNote, ProcedureEdit, Span } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { matchesWords } from "../commands";

export type SlashId = "link" | "taskLink" | "task" | "decision" | "section" | "input" | "heading1" | "heading2" | "heading3" | "bullets" | "numbers" | "quote" | "code" | "diagram" | "math" | "table" | "date" | "template";

/** A "/" item: its name and its per-locale keywords; `procedure` for one offered only in a procedure note. */
export interface SlashItem {
  readonly id: SlashId;
  readonly name: MessageKey;
  readonly keywords: MessageKey;
  readonly procedure?: true;
}

/**
 * The items in order, each with its name and its per-locale keywords (R-3.6.99; no locale
 * branches, E4). Decision, Section and Input, after Task, are offered only in a procedure note
 * (R-3.10.53); their names are the cheat sheet's (R-3.6.165).
 */
export const SLASH_ITEMS: readonly SlashItem[] = [
  { id: "link", name: "slash.link", keywords: "slash.link.keywords" },
  { id: "taskLink", name: "slash.taskLink", keywords: "slash.taskLink.keywords" },
  { id: "task", name: "format.task", keywords: "slash.task.keywords" },
  { id: "decision", name: "procedure.helpDecision", keywords: "slash.decision.keywords", procedure: true },
  { id: "section", name: "procedure.helpSection", keywords: "slash.section.keywords", procedure: true },
  { id: "input", name: "procedure.helpInput", keywords: "slash.input.keywords", procedure: true },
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

/**
 * The items whose name or keywords hold every word of `filter`, ignoring case and accents, in
 * order; the procedure items only when `procedure` (the note is one by the core's check).
 */
export function slashMatches(filter: string, say: (key: MessageKey) => string, locale: string, procedure = false): readonly SlashItem[] {
  return SLASH_ITEMS.filter((item) => (procedure || item.procedure !== true) && matchesWords(`${say(item.name)} ${say(item.keywords)}`, filter, locale));
}

/** The cursor's place `unit` (UTF-16, from the line's start) in `line` as UTF-8 bytes: the core's column. */
export function utf8Column(line: string, unit: number): number {
  return new OffsetMap(line).toByte(unit);
}

/**
 * The core's procedure edit (R-3.10.53) of `text` as one editor change: its byte spans and
 * selection made the editor's positions, one undo step of its own.
 */
export function procedureChange(text: string, edit: ProcedureEdit): TransactionSpec {
  const map = new OffsetMap(text);
  const changes = edit.changes.map((c) => ({ ...map.range(c.span), insert: c.insert }));
  let after = "";
  let from = 0;
  for (const c of changes) {
    after += text.slice(from, c.from) + c.insert;
    from = c.to;
  }
  after += text.slice(from);
  const out = new OffsetMap(after);
  return {
    changes,
    selection: EditorSelection.single(out.toUnit(edit.selection.start), out.toUnit(edit.selection.end)),
    annotations: [isolateHistory.of("full"), Transaction.userEvent.of("input.format")],
    scrollIntoView: true,
  };
}

/**
 * Runs a procedure item (R-3.10.53): asks the core for its edit of the editor's text, the cursor
 * at `at()` (its line, and its column in UTF-8 bytes), and applies it as one change. Text typed
 * while the core answered asks again (at most three times); false when it never settled. When
 * `wanted()` is false once the core answered (the item's field was closed meanwhile), nothing is
 * written and the answer is null.
 */
export async function runProcedureItem(
  editor: EditorView,
  ask: (text: string, line: number, column: number) => Promise<ProcedureEdit>,
  at: () => number = () => editor.state.selection.main.head,
  wanted: () => boolean = () => true,
): Promise<boolean | null> {
  for (let tries = 0; tries < 3; tries++) {
    const doc = editor.state.doc;
    const pos = Math.min(at(), doc.length);
    const line = doc.lineAt(pos);
    const text = doc.toString();
    const edit = await ask(text, line.number, utf8Column(line.text, pos - line.from));
    if (!wanted()) return null;
    if (editor.state.doc !== doc) continue;
    editor.dispatch(procedureChange(text, edit));
    return true;
  }
  return false;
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
