// SPDX-License-Identifier: AGPL-3.0-or-later
// The formatting toolbar's and the list keys' edits (R-3.6.50, R-3.6.51), as plain text edits
// to the editor. What a line is (a heading, a list item, a task, a quote) and where its markers
// and styles are comes only from the core's parse of the editor's current text (E12); this file
// reads no markdown. It only reads the characters at the spans the core gave (a marker's first
// character, the digits of an ordered marker) and whitespace.
import { isolateHistory } from "@codemirror/commands";
import { type ChangeSpec, EditorSelection, type EditorState, type Line, type TransactionSpec } from "@codemirror/state";
import { OffsetMap } from "../../core/spans";
import type { InlineKind, ParsedNote } from "../../core/types";

export type ListKind = "bullet" | "ordered" | "task";

/** A list item as the editor needs it, in UTF-16 offsets of the parsed text. */
export interface ItemInfo {
  readonly index: number;
  readonly line: number;
  readonly lastLine: number;
  readonly kind: ListKind;
  readonly parent: number | null;
  readonly markerFrom: number;
  readonly markerTo: number;
  /** Where the item's text starts: after the marker (and checkbox) and one space. */
  readonly contentFrom: number;
}

interface HeadingInfo {
  readonly level: number;
  /** The line the heading's text is on (its first line). */
  readonly line: number;
  /** An ATX `#` run (with the space after it), or a setext underline line. */
  readonly atx: boolean;
  readonly markerFrom: number;
  readonly markerTo: number;
}

interface StyleInfo {
  readonly kind: InlineKind;
  readonly from: number;
  readonly to: number;
  readonly openTo: number;
  readonly closeFrom: number;
}

/** A fenced code block, in UTF-16 offsets (R-3.1.58). */
interface FenceInfo {
  readonly line: number;
  readonly lastLine: number;
  /** The opening fence run. */
  readonly openFrom: number;
  readonly openTo: number;
  /** The closing fence run, when the block is closed. */
  readonly close: { readonly from: number; readonly to: number } | null;
  /** The core's code of the block, its lines' container prefixes taken away. */
  readonly code: string;
}

export interface LinkInfo {
  readonly from: number;
  readonly to: number;
  readonly wiki: boolean;
  readonly text: string;
}

/** The core's parse of the editor's text, indexed by line for the toolbar and the list keys. */
export class ParseModel {
  readonly items: readonly ItemInfo[];
  private readonly itemByLine = new Map<number, ItemInfo>();
  private readonly headingByLine = new Map<number, HeadingInfo>();
  /** A setext heading's underline line, to its text's line. */
  private readonly underlineOf = new Map<number, number>();
  private readonly quotesByLine = new Map<number, { from: number; to: number }[]>();
  readonly styles: readonly StyleInfo[];
  readonly links: readonly LinkInfo[];
  readonly fences: readonly FenceInfo[];
  /**
   * The lines a code block, block quote, thematic break or table starts on (R-3.1.64), with where
   * its content starts and whether it is an indented (unfenced) code block.
   */
  private readonly blockStarts = new Map<number, { from: number; indentedCode: boolean }[]>();
  /** How many list items start on each line (`- - x` has two). */
  private readonly itemsOnLine = new Map<number, number>();

  constructor(parsed: ParsedNote, state: EditorState) {
    const text = state.doc.toString();
    const map = new OffsetMap(text);
    const lineOf = (pos: number) => state.doc.lineAt(Math.min(pos, state.doc.length)).number;
    this.items = parsed.list_items.map((item, index) => {
      const marker = map.range(item.marker_span);
      const checkbox = item.checkbox_span === undefined || item.task === null ? undefined : map.range(item.checkbox_span);
      const end = checkbox?.to ?? marker.to;
      const first = text[marker.from] ?? "-";
      const kind: ListKind = checkbox !== undefined ? "task" : first >= "0" && first <= "9" ? "ordered" : "bullet";
      return {
        index,
        line: item.line,
        lastLine: item.last_line,
        kind,
        parent: item.parent,
        markerFrom: marker.from,
        markerTo: marker.to,
        contentFrom: text[end] === " " ? end + 1 : end,
      };
    });
    for (const item of this.items) {
      this.itemByLine.set(item.line, item);
      this.itemsOnLine.set(item.line, (this.itemsOnLine.get(item.line) ?? 0) + 1);
    }
    const addBlock = (line: number, from: number, indentedCode: boolean) => {
      const list = this.blockStarts.get(line) ?? [];
      list.push({ from, indentedCode });
      this.blockStarts.set(line, list);
    };
    for (const block of parsed.code_blocks) addBlock(block.line, map.toUnit(block.content_span.start), !block.fenced);
    for (const block of parsed.blocks ?? []) addBlock(block.line, -1, false);
    for (const heading of parsed.headings) {
      const marker = map.range(heading.marker_span);
      const atx = text[marker.from] === "#";
      this.headingByLine.set(heading.line, { level: heading.level, line: heading.line, atx, markerFrom: marker.from, markerTo: atx && text[marker.to] === " " ? marker.to + 1 : marker.to });
      if (!atx) this.underlineOf.set(lineOf(marker.from), heading.line);
    }
    for (const span of parsed.quote_markers ?? []) {
      const range = map.range(span);
      const line = lineOf(range.from);
      const list = this.quotesByLine.get(line) ?? [];
      list.push(range);
      this.quotesByLine.set(line, list);
    }
    this.styles = (parsed.inline_styles ?? []).map((style) => {
      const span = map.range(style.span);
      return { kind: style.kind, from: span.from, to: span.to, openTo: map.toUnit(style.open_span.end), closeFrom: map.toUnit(style.close_span.start) };
    });
    this.links = parsed.links.map((link) => ({ ...map.range(link.span), wiki: link.syntax === "wiki", text: link.text ?? "" }));
    this.fences = parsed.code_blocks.flatMap((block) => {
      const [open, close] = block.fence_spans ?? [];
      if (!block.fenced || open === undefined) return [];
      const opening = map.range(open);
      return [{ line: block.line, lastLine: block.last_line, openFrom: opening.from, openTo: opening.to, close: close === undefined ? null : map.range(close), code: block.code }];
    });
  }

  /**
   * Whether a code block, block quote, thematic break or table starts on `line`. Given `after`, an
   * indented code block starting at or after that offset is not counted: it is the text of a list
   * item whose marker ends there, more than four spaces past it (R-3.6.136).
   */
  blockStartsOn(line: number, after?: number): boolean {
    return (this.blockStarts.get(line) ?? []).some((block) => !(after !== undefined && block.indentedCode && block.from >= after));
  }

  /** How many list items start on `line`. */
  itemsStartingOn(line: number): number {
    return this.itemsOnLine.get(line) ?? 0;
  }

  /** The fenced code block `line` is in. */
  fence(line: number): FenceInfo | undefined {
    return this.fences.find((fence) => fence.line <= line && line <= fence.lastLine);
  }

  item(line: number): ItemInfo | undefined {
    return this.itemByLine.get(line);
  }

  heading(line: number): HeadingInfo | undefined {
    return this.headingByLine.get(line);
  }

  /** The line of the setext heading whose underline `line` is. */
  underlined(line: number): number | undefined {
    return this.underlineOf.get(line);
  }

  /** Where a line's text starts after its blockquote markers (and the space after the last). */
  quoteEnd(line: Line): number {
    const last = this.quotesByLine.get(line.number)?.at(-1);
    if (last === undefined) return line.from;
    return line.text[last.to - line.from] === " " ? last.to + 1 : last.to;
  }

  quoted(line: number): boolean {
    return this.quotesByLine.has(line);
  }

  firstQuote(line: number): { from: number; to: number } | undefined {
    return this.quotesByLine.get(line)?.[0];
  }
}

/** Which toolbar buttons show pressed (R-3.6.50). `heading`: the level, 0 for plain text. */
export interface FormatState {
  readonly heading: number;
  readonly strong: boolean;
  readonly emphasis: boolean;
  readonly strikethrough: boolean;
  readonly code: boolean;
  readonly link: boolean;
  readonly bullet: boolean;
  readonly ordered: boolean;
  readonly task: boolean;
  readonly quote: boolean;
  readonly codeBlock: boolean;
}

export const PLAIN: FormatState = { heading: 0, strong: false, emphasis: false, strikethrough: false, code: false, link: false, bullet: false, ordered: false, task: false, quote: false, codeBlock: false };

/** The first and last line numbers the main selection touches (the cursor's line for a cursor). */
function selectedRange(state: EditorState): { readonly first: number; readonly last: number } {
  const { from, to } = state.selection.main;
  const first = state.doc.lineAt(from).number;
  // A selection ending at the start of a line doesn't take that line in.
  let last = state.doc.lineAt(to).number;
  if (last > first && state.doc.line(last).from === to) last -= 1;
  return { first, last };
}

/** The lines the main selection touches: the non-blank ones, or the cursor's line. */
function selectedLines(state: EditorState): Line[] {
  const { first, last } = selectedRange(state);
  const lines: Line[] = [];
  for (let n = first; n <= last; n += 1) lines.push(state.doc.line(n));
  const filled = lines.filter((l) => l.text.trim() !== "");
  return filled.length > 0 ? filled : lines.slice(0, 1);
}

/** Whether a range lies in a span; an empty one (a cursor) only strictly inside it. */
function inside(from: number, to: number, spanFrom: number, spanTo: number): boolean {
  return from === to ? spanFrom < from && from < spanTo : spanFrom <= from && to <= spanTo;
}

function innermostStyle(model: ParseModel, kind: InlineKind, from: number, to: number): StyleInfo | undefined {
  let found: StyleInfo | undefined;
  for (const style of model.styles) if (style.kind === kind && inside(from, to, style.from, style.to) && (found === undefined || style.from >= found.from)) found = style;
  return found;
}

function linkAt(model: ParseModel, from: number, to: number): LinkInfo | undefined {
  return model.links.find((link) => inside(from, to, link.from, link.to));
}

/** The link the main selection is in (as the Link button shows pressed), if any. */
export function selectedLink(state: EditorState, model: ParseModel): LinkInfo | undefined {
  return linkAt(model, state.selection.main.from, state.selection.main.to);
}

/**
 * The selected lines a heading level applies to: a setext heading's underline stands for its
 * heading's line, which it belongs to (taken once).
 */
function headingLines(state: EditorState, model: ParseModel): Line[] {
  const numbers = new Set(selectedLines(state).map((line) => model.underlined(line.number) ?? line.number));
  return [...numbers].map((n) => state.doc.line(n));
}

export function formatState(state: EditorState, model: ParseModel): FormatState {
  const { from, to } = state.selection.main;
  const lines = selectedLines(state);
  const levels = new Set(headingLines(state, model).map((line) => model.heading(line.number)?.level ?? 0));
  const every = (test: (line: Line) => boolean) => lines.every(test);
  const kind = (k: ListKind) => every((line) => model.item(line.number)?.kind === k);
  return {
    heading: levels.size === 1 ? ([...levels][0] ?? 0) : 0,
    strong: innermostStyle(model, "strong", from, to) !== undefined,
    emphasis: innermostStyle(model, "emphasis", from, to) !== undefined,
    strikethrough: innermostStyle(model, "strikethrough", from, to) !== undefined,
    code: innermostStyle(model, "code", from, to) !== undefined,
    link: linkAt(model, from, to) !== undefined,
    bullet: kind("bullet"),
    ordered: kind("ordered"),
    task: kind("task"),
    quote: every((line) => model.quoted(line.number)),
    codeBlock: model.fence(state.doc.lineAt(from).number) !== undefined,
  };
}

const DELIMITERS: Readonly<Record<InlineKind, string>> = { strong: "**", emphasis: "*", strikethrough: "~~", code: "`" };

/** Bold, italic, strikethrough or code: removes the style the selection is in, else wraps it. */
export function toggleInline(state: EditorState, model: ParseModel, kind: InlineKind): TransactionSpec {
  const { from, to } = state.selection.main;
  const style = innermostStyle(model, kind, from, to);
  if (style !== undefined) {
    return {
      changes: [
        { from: style.from, to: style.openTo },
        { from: style.closeFrom, to: style.to },
      ],
    };
  }
  const mark = DELIMITERS[kind];
  if (from === to) {
    return { changes: { from, insert: mark + mark }, selection: EditorSelection.cursor(from + mark.length) };
  }
  // Each line's selected text, without the spaces around it: `**word** `, not `**word **`.
  const changes: { from: number; insert: string }[] = [];
  let first = from;
  let last = to;
  for (let n = state.doc.lineAt(from).number; n <= state.doc.lineAt(to).number; n += 1) {
    const line = state.doc.line(n);
    let start = Math.max(from, line.from);
    let end = Math.min(to, line.to);
    while (start < end && /\s/.test(state.doc.sliceString(start, start + 1))) start += 1;
    while (end > start && /\s/.test(state.doc.sliceString(end - 1, end))) end -= 1;
    if (start === end) continue;
    if (changes.length === 0) first = start;
    last = end;
    changes.push({ from: start, insert: mark }, { from: end, insert: mark });
  }
  if (changes.length === 0) return {};
  const inserted = changes.length * mark.length;
  return { changes, selection: EditorSelection.range(first + mark.length, last + inserted - mark.length) };
}

/** A link: removes the one the selection is in (keeping its text), else makes the selection one. */
export function toggleLink(state: EditorState, model: ParseModel): TransactionSpec {
  const { from, to } = state.selection.main;
  const link = linkAt(model, from, to);
  if (link !== undefined) {
    // A wiki link keeps its text after `|` (R-3.1.23), else what is between its brackets.
    const text = link.wiki && link.text === "" ? state.doc.sliceString(link.from, link.to).replace(/^!?\[\[/, "").replace(/\]\]$/, "") : link.text;
    return { changes: { from: link.from, to: link.to, insert: text }, selection: EditorSelection.cursor(link.from + text.length) };
  }
  const selected = state.doc.sliceString(from, to);
  const insert = `[${selected}]()`;
  // The cursor goes where the next thing to type is: the text, or the address.
  const cursor = selected === "" ? from + 1 : from + insert.length - 1;
  return { changes: { from, to, insert }, selection: EditorSelection.cursor(cursor) };
}

/**
 * A line format's changes with the selection kept on the same text (R-3.6.50): a marker put in
 * where the cursor (or a selection's end) is goes in front of it, and one taken away or replaced
 * around it leaves it where that text now starts. CodeMirror's own mapping keeps a position in
 * front of text inserted at it, which left the cursor before a new `# ` or `- `.
 */
function keepingText(state: EditorState, changes: ChangeSpec): TransactionSpec {
  const set = state.changes(changes);
  const touched: { fromA: number; toA: number; toB: number }[] = [];
  set.iterChanges((fromA, toA, _fromB, toB) => {
    touched.push({ fromA, toA, toB });
  });
  // A position in (or at either end of) a marker put in, replaced or taken away goes after what
  // now stands there: the line's text. Anywhere else it moves with the text around it.
  const map = (pos: number) => touched.find((c) => c.fromA <= pos && pos <= c.toA)?.toB ?? set.mapPos(pos, 1);
  const ranges = state.selection.ranges.map((range) => EditorSelection.range(map(range.anchor), map(range.head)));
  return { changes: set, selection: EditorSelection.create(ranges, state.selection.mainIndex) };
}

/** Where a plain line's text starts: after its quote markers and its indentation. */
function textStart(model: ParseModel, line: Line): number {
  let at = model.quoteEnd(line);
  while (at < line.to && (line.text[at - line.from] === " " || line.text[at - line.from] === "\t")) at += 1;
  return at;
}

/**
 * Sets the heading level (0: plain text) of the selected lines. `toggle` (the shortcuts) makes a
 * line that already has the level plain text.
 */
export function setHeading(state: EditorState, model: ParseModel, level: number, toggle = false): TransactionSpec {
  const lines = headingLines(state, model);
  const target = toggle && lines.every((line) => model.heading(line.number)?.level === level) ? 0 : level;
  const marker = target === 0 ? "" : `${"#".repeat(target)} `;
  const changes: { from: number; to?: number; insert?: string }[] = [];
  for (const line of lines) {
    const heading = model.heading(line.number);
    if (heading?.atx === true) {
      changes.push({ from: heading.markerFrom, to: heading.markerTo, insert: marker });
    } else if (heading !== undefined) {
      // A setext heading: its underline line goes, the `#` run comes.
      const underline = state.doc.lineAt(heading.markerFrom);
      if (marker !== "") changes.push({ from: textStart(model, line), insert: marker });
      changes.push({ from: underline.from - 1, to: underline.to });
    } else if (marker !== "") {
      const item = model.item(line.number);
      // A task line is never a heading (its text is the task's title, R-3.1.11).
      if (item?.kind === "task") continue;
      changes.push({ from: item?.contentFrom ?? textStart(model, line), insert: marker });
    }
  }
  return keepingText(state, changes);
}

function markerText(kind: ListKind, n: number, bullet = "-"): string {
  if (kind === "ordered") return `${String(n)}. `;
  return kind === "task" ? `${bullet} [ ] ` : `${bullet} `;
}

/** Makes the selected lines bullets, numbered items or tasks; when they all are, plain lines. */
export function toggleList(state: EditorState, model: ParseModel, kind: ListKind): TransactionSpec {
  const lines = selectedLines(state);
  const changes: { from: number; to?: number; insert?: string }[] = [];
  if (lines.every((line) => model.item(line.number)?.kind === kind)) {
    for (const line of lines) {
      const item = model.item(line.number);
      if (item !== undefined) changes.push({ from: item.markerFrom, to: item.contentFrom });
    }
    return keepingText(state, changes);
  }
  lines.forEach((line, at) => {
    const item = model.item(line.number);
    const bullet = item !== undefined && item.kind !== "ordered" ? state.doc.sliceString(item.markerFrom, item.markerFrom + 1) : "-";
    const insert = markerText(kind, at + 1, bullet);
    if (item !== undefined) changes.push({ from: item.markerFrom, to: item.contentFrom, insert });
    else changes.push({ from: textStart(model, line), insert });
  });
  return keepingText(state, changes);
}

/**
 * The items "Make into tasks" takes in (R-3.6.136): each item one of whose own non-blank lines
 * (its lines outside the items nested in it) the main selection touches, or the cursor is on, with every
 * item nested under it, at every depth (lists-to-tasks §3.1, owner's answer to §Q2). A selection
 * ending at the start of a line doesn't take that line in.
 */
function itemsTaken(state: EditorState, model: ParseModel): ItemInfo[] {
  const { first, last } = selectedRange(state);
  const children = new Map<number, ItemInfo[]>();
  for (const item of model.items) {
    if (item.parent === null) continue;
    const list = children.get(item.parent) ?? [];
    list.push(item);
    children.set(item.parent, list);
  }
  const filled = (n: number) => state.doc.line(n).text.trim() !== "";
  /** Whether a non-blank line in `first..last` is one of `item`'s own lines. */
  const ownLineSelected = (item: ItemInfo): boolean => {
    const end = Math.min(last, item.lastLine);
    let at = Math.max(first, item.line);
    const gapHasText = (upTo: number) => {
      for (let n = at; n <= Math.min(upTo, end); n += 1) if (filled(n)) return true;
      return false;
    };
    for (const child of children.get(item.index) ?? []) {
      if (at > end) return false;
      if (child.lastLine < at) continue;
      if (gapHasText(child.line - 1)) return true;
      at = Math.max(at, child.lastLine + 1);
    }
    return gapHasText(end);
  };
  const taken = new Set<number>();
  // An item's parent comes before it in the core's list, so one pass takes every depth.
  for (const item of model.items) {
    if ((item.parent !== null && taken.has(item.parent)) || (item.lastLine >= first && item.line <= last && ownLineSelected(item))) taken.add(item.index);
  }
  return model.items.filter((item) => taken.has(item.index));
}

/**
 * Where `[ ] ` goes to make `item` a task (R-3.1.11), or null when it is not made one: a task
 * already; a quoted item or one that starts on another item's line (neither can be a task); an
 * empty item; one whose first line is a heading, a code block, a quote, a rule or a table (it
 * would change what that is). The checkbox goes where the item's text starts, so the spaces after
 * the marker stay; after more than four spaces (the text is then code), after the first one, but
 * only when the item is that one line and the next line is blank, missing or starts another item:
 * the code becomes a paragraph, and a line below it could otherwise become part of that paragraph
 * (a nested `2)` item, say) and lose its task.
 */
function taskInsertion(state: EditorState, model: ParseModel, item: ItemInfo): number | null {
  if (item.kind === "task" || model.quoted(item.line) || model.itemsStartingOn(item.line) !== 1) return null;
  if (model.heading(item.line) !== undefined || model.blockStartsOn(item.line, codeMayBecomeText(state, model, item) ? item.markerTo : undefined)) return null;
  const line = state.doc.line(item.line);
  if (!/^[ \t]*$/u.test(line.text.slice(0, item.markerFrom - line.from))) return null;
  const after = line.text.slice(item.markerTo - line.from);
  const space = /^[ \t]*/u.exec(after)?.[0] ?? "";
  if (space === "" || space.length === after.length) return null;
  return space === "\t" || /^ {1,4}$/u.test(space) ? item.markerTo + space.length : item.markerTo + 1;
}

/**
 * Whether an item whose text is indented code may have that code turned into its first paragraph
 * by a checkbox without changing the lines below: it has no other line, and the next line ends a
 * paragraph (blank, the end of the text, or another item's start).
 */
function codeMayBecomeText(state: EditorState, model: ParseModel, item: ItemInfo): boolean {
  if (item.lastLine !== item.line) return false;
  const next = item.line + 1;
  return next > state.doc.lines || state.doc.line(next).text.trim() === "" || model.itemsStartingOn(next) > 0;
}

/** Where "Make into tasks" puts a checkbox (R-3.6.136): one offset per item it makes a task, in order. */
export function tasksToMake(state: EditorState, model: ParseModel): number[] {
  return itemsTaken(state, model).flatMap((item) => {
    const at = taskInsertion(state, model, item);
    return at === null ? [] : [at];
  });
}

/**
 * "Make into tasks" (R-3.6.136): the selected bullets and numbered items, and every item nested
 * under them, become open tasks by `[ ] ` put in where each one's text starts; nothing else
 * changes, and the selection stays on the same text. Null when no item is made a task.
 */
export function makeIntoTasks(state: EditorState, model: ParseModel): TransactionSpec | null {
  const at = tasksToMake(state, model);
  if (at.length === 0) return null;
  // One undo step of its own, never joined to the typing just before it.
  return { ...keepingText(state, at.map((from) => ({ from, insert: "[ ] " }))), annotations: isolateHistory.of("full") };
}

/** Quotes the selected lines; when they all are quoted, takes their first `>` away. */
export function toggleQuote(state: EditorState, model: ParseModel): TransactionSpec {
  const lines = selectedLines(state);
  const changes: { from: number; to?: number; insert?: string }[] = [];
  if (lines.every((line) => model.quoted(line.number))) {
    for (const line of lines) {
      const marker = model.firstQuote(line.number);
      if (marker === undefined) continue;
      changes.push({ from: marker.from, to: state.doc.sliceString(marker.to, marker.to + 1) === " " ? marker.to + 1 : marker.to });
    }
  } else {
    for (const line of lines) changes.push({ from: line.from, insert: "> " });
  }
  return keepingText(state, changes);
}

/**
 * Code block (R-3.6.50, R-3.6.53): in a fenced block, takes its fence lines away, keeping the
 * code; else puts the selected lines between a ```` ``` ```` line and a closing one, or, with
 * nothing selected, puts an empty block in (on an empty line, there; else after the cursor's
 * line) with the cursor on its empty line.
 */
export function toggleCodeBlock(state: EditorState, model: ParseModel): TransactionSpec {
  const { from, to } = state.selection.main;
  const fence = model.fence(state.doc.lineAt(from).number);
  if (fence !== undefined) {
    const open = state.doc.lineAt(fence.openFrom);
    const close = fence.close === null ? null : state.doc.lineAt(fence.close.from);
    const item = itemOpening(model, open.number, fence.openFrom);
    const changes: { from: number; to: number }[] = [];
    if (item === undefined) {
      changes.push({ from: open.from, to: Math.min(open.to + 1, state.doc.length) });
    } else {
      // The fence opens a list item (`- ```js`): the item and its marker stay, and its first
      // code line moves up into it, its continuation indentation gone.
      const codeLine = open.number + 1;
      if (codeLine <= Math.min(fence.lastLine, state.doc.lines) && (close === null || codeLine < close.number)) {
        const next = state.doc.line(codeLine);
        const prefix = continuation(state, model, open, fence.openFrom);
        let k = 0;
        while (k < prefix.length && next.text[k] === prefix[k]) k += 1;
        changes.push({ from: item.contentFrom, to: next.from + k });
      } else {
        changes.push({ from: item.contentFrom, to: open.to });
      }
    }
    if (close !== null) changes.push({ from: close.from === 0 ? 0 : close.from - 1, to: close.to });
    return keepingText(state, changes);
  }
  const first = state.doc.lineAt(from);
  if (from === to) {
    if (first.text.trim() === "") return { changes: { from: first.from, to: first.to, insert: "```\n\n```" }, selection: EditorSelection.cursor(first.from + 4) };
    return { changes: { from: first.to, insert: "\n```\n\n```" }, selection: EditorSelection.cursor(first.to + 5) };
  }
  const lines = selectedLines(state);
  const firstLine = lines[0] ?? first;
  const lastLine = lines.at(-1) ?? first;
  // A fence longer than every backtick fence in the selected lines, and every backtick run that
  // starts a line of a fenced block's code (a ``` line in a ~~~ block), so none of them closes it
  // (CommonMark: a closing fence is at least as long as the opening one).
  let longest = 2;
  for (const f of model.fences) {
    if (f.lastLine < firstLine.number || f.line > lastLine.number) continue;
    for (const run of [{ from: f.openFrom, to: f.openTo }, f.close]) {
      if (run !== null && state.doc.sliceString(run.from, run.from + 1) === "`") longest = Math.max(longest, run.to - run.from);
    }
    for (const codeLine of f.code.split("\n")) {
      const ticks = /^[ \t]*(`+)/.exec(codeLine)?.[1];
      if (ticks !== undefined) longest = Math.max(longest, ticks.length);
    }
  }
  const run = "`".repeat(longest + 1);
  return {
    changes: [
      { from: firstLine.from, insert: `${run}\n` },
      { from: lastLine.to, insert: `\n${run}` },
    ],
    selection: EditorSelection.range(firstLine.from + run.length + 1, lastLine.to + run.length + 1),
  };
}

/**
 * Where a new table goes (R-3.6.66): the core's `table` text (R-3.1.69) on lines of its own, on the
 * cursor's line when it is empty, else after it, a blank line kept on either side where text would
 * touch it (so the line before stays out of it and the line after is no row of it). With
 * `replaceSelection`, the selected text is replaced (the cells "Insert table" makes of the
 * tab-separated text selected, or pasted cells), the text before and after it on its first and last
 * lines kept on lines of their own. `inTable`: the table the selection is in, if any (an edited
 * cell's, an "Edit as text" table's): the new table goes after its last line, so it is not split,
 * and nothing in it is replaced.
 * `tableFrom`: where the table starts in the new text.
 */
export function placeTable(state: EditorState, table: string, replaceSelection: boolean, inTable: { readonly to: number } | null = null): TransactionSpec & { readonly tableFrom: number } {
  const { doc } = state;
  const main = state.selection.main;
  const blank = (n: number) => n < 1 || n > doc.lines || doc.line(n).text.trim() === "";
  // The text the table takes the place of: the selection, an empty cursor line, or nothing (after
  // the selection's last line, or the table's, which stays as it is).
  let from: number;
  let to: number;
  if (inTable === null && replaceSelection && !main.empty) {
    from = main.from;
    to = main.to;
  } else {
    const line = doc.lineAt(inTable === null ? main.to : inTable.to);
    from = inTable === null && line.text.trim() === "" ? line.from : line.to;
    to = line.to;
  }
  const first = doc.lineAt(from);
  const last = doc.lineAt(to);
  // Text kept before it on its first line ends there, a blank line after it; else the line goes.
  const keepsBefore = doc.sliceString(first.from, from).trim() !== "";
  if (!keepsBefore) from = first.from;
  const keepsAfter = doc.sliceString(to, last.to).trim() !== "";
  if (!keepsAfter) to = last.to;
  const before = keepsBefore ? "\n\n" : blank(first.number - 1) ? "" : "\n";
  const after = keepsAfter ? "\n\n" : blank(last.number + 1) ? "" : "\n";
  const tableFrom = from + before.length;
  return {
    changes: { from, to, insert: `${before}${table}${after}` },
    selection: EditorSelection.cursor(tableFrom),
    tableFrom,
  };
}

/** The innermost list item whose own line is `line` and whose text the fence at `openFrom` starts. */
function itemOpening(model: ParseModel, line: number, openFrom: number): ItemInfo | undefined {
  let found: ItemInfo | undefined;
  for (const item of model.items) if (item.line === line && item.contentFrom <= openFrom && (found === undefined || item.contentFrom > found.contentFrom)) found = item;
  return found;
}

/**
 * What a line under `line` starts with to stay in its containers up to `upTo`: its quote markers
 * and indentation as written, each list marker on it (and the space after) as spaces.
 */
function continuation(state: EditorState, model: ParseModel, line: Line, upTo: number): string {
  let out = "";
  let pos = line.from;
  const items = model.items.filter((item) => item.line === line.number && item.contentFrom <= upTo).sort((a, b) => a.markerFrom - b.markerFrom);
  for (const item of items) {
    out += state.doc.sliceString(pos, item.markerFrom) + " ".repeat(item.contentFrom - item.markerFrom);
    pos = item.contentFrom;
  }
  return out + state.doc.sliceString(pos, upTo);
}

/**
 * Enter at the end of a code block's opening fence (```` ``` ````, a language after it if any)
 * that has no closing fence yet (R-3.6.53): the closing fence goes in too, the cursor on the empty
 * line between. Null otherwise.
 */
export function closeFence(state: EditorState, model: ParseModel): TransactionSpec | null {
  if (state.selection.ranges.length !== 1 || !state.selection.main.empty) return null;
  const at = state.selection.main.head;
  const line = state.doc.lineAt(at);
  const fence = model.fence(line.number);
  if (fence?.close !== null || at !== line.to || state.doc.lineAt(fence.openFrom).number !== line.number) return null;
  // Only while nothing is written after it: a block whose code is there already is left alone.
  if (state.doc.sliceString(line.to).trim() !== "") return null;
  // In a list item the new lines are the item's text: its marker becomes spaces.
  const prefix = continuation(state, model, line, fence.openFrom);
  const run = state.doc.sliceString(fence.openFrom, fence.openTo);
  const insert = `\n${prefix}\n${prefix}${run}`;
  return { changes: { from: at, insert }, selection: EditorSelection.cursor(at + 1 + prefix.length), scrollIntoView: true };
}

/** The number an ordered item's marker carries, and its delimiter (`.` or `)`). */
function ordinal(state: EditorState, item: ItemInfo): { n: number; delimiter: string } {
  const marker = state.doc.sliceString(item.markerFrom, item.markerTo);
  return { n: Number.parseInt(marker.slice(0, -1), 10), delimiter: marker.slice(-1) };
}

/**
 * Enter on a list item or task (R-3.6.51): the next line continues the list (`- `, the next
 * number, `- [ ] `), with the same indentation and quote markers; on an empty item, the marker
 * goes and the line is plain text. Null when Enter does what it always does.
 */
export function continueList(state: EditorState, model: ParseModel): TransactionSpec | null {
  if (state.selection.ranges.length !== 1) return null;
  const { from, to } = state.selection.main;
  const line = state.doc.lineAt(from);
  const item = model.item(line.number);
  if (item === undefined || from < item.contentFrom || to > line.to) return null;
  if (state.doc.sliceString(item.contentFrom, line.to).trim() === "") {
    // An empty item ends the list: its marker (and checkbox) goes.
    return { changes: { from: item.markerFrom, to: line.to }, selection: EditorSelection.cursor(item.markerFrom) };
  }
  const prefix = state.doc.sliceString(line.from, item.markerFrom);
  const bullet = state.doc.sliceString(item.markerFrom, item.markerFrom + 1);
  const changes: { from: number; to?: number; insert: string }[] = [];
  let marker: string;
  if (item.kind === "ordered") {
    const { n, delimiter } = ordinal(state, item);
    marker = `${String(n + 1)}${delimiter} `;
    // The items after it in the same list move up by one while they count on from it.
    let expected = n + 1;
    for (const next of model.items) {
      if (next.index <= item.index || next.parent !== item.parent || next.kind !== "ordered") continue;
      const at = ordinal(state, next);
      if (at.n !== expected || at.delimiter !== delimiter) break;
      changes.push({ from: next.markerFrom, to: next.markerTo, insert: `${String(at.n + 1)}${delimiter}` });
      expected += 1;
    }
  } else {
    marker = item.kind === "task" ? `${bullet} [ ] ` : `${bullet} `;
  }
  const insert = `\n${prefix}${marker}`;
  changes.unshift({ from, to, insert });
  return { changes, selection: EditorSelection.cursor(from + insert.length), scrollIntoView: true };
}

/** The whitespace a line's text is indented by, after its quote markers. */
function indentation(state: EditorState, model: ParseModel, line: Line): { from: number; text: string } {
  const from = model.quoteEnd(line);
  const text = /^[ \t]*/.exec(state.doc.sliceString(from, line.to))?.[0] ?? "";
  return { from, text };
}

/** The columns a run of spaces and tabs takes (a tab to the next multiple of 4, as CommonMark). */
function columns(text: string): number {
  let n = 0;
  for (const c of text) n = c === "\t" ? n + 4 - (n % 4) : n + 1;
  return n;
}

/**
 * Tab and Shift+Tab on a list item (R-3.6.51): the item and the lines under it move in under
 * the item before it (to the column after that item's marker, "- " or "1. ", never after a
 * task's "[ ] "), or out to its parent's indentation. A note indented with tabs gets tabs. Null
 * when the cursor's line is not a list item.
 */
export function indentItem(state: EditorState, model: ParseModel, out: boolean): TransactionSpec | null {
  const line = state.doc.lineAt(state.selection.main.head);
  const item = model.item(line.number);
  if (item === undefined) return null;
  const current = indentation(state, model, line);
  let target: string | null = null;
  if (out) {
    const parent = item.parent === null ? undefined : model.items[item.parent];
    if (parent !== undefined) target = indentation(state, model, state.doc.line(parent.line)).text;
  } else {
    const sibling = [...model.items].reverse().find((other) => other.index < item.index && other.parent === item.parent);
    if (sibling !== undefined) {
      const siblingLine = state.doc.line(sibling.line);
      const own = indentation(state, model, siblingLine).text;
      // Under the sibling's marker's content (after "- ", "1. "), never after a task's "[ ] ": that
      // would be four columns past where the item's content starts, which Markdown reads as text
      // in the item, not a nested item (the subtask the key was pressed for, R-3.6.51).
      const markerEnd = state.doc.sliceString(sibling.markerTo, sibling.markerTo + 1) === " " ? sibling.markerTo + 1 : sibling.markerTo;
      const width = columns(state.doc.sliceString(model.quoteEnd(siblingLine), markerEnd));
      target = own.includes("\t") || current.text.includes("\t") ? `${own}\t` : " ".repeat(width);
    }
  }
  // Nowhere to go (the first item can't go in, a top-level one can't go out): the key does nothing.
  if (target === null) return {};
  const changes: { from: number; to: number; insert: string }[] = [];
  const delta = columns(target) - columns(current.text);
  for (let n = item.line; n <= Math.min(item.lastLine, state.doc.lines); n += 1) {
    const l = state.doc.line(n);
    if (l.text.trim() === "") continue;
    const at = indentation(state, model, l);
    let next: string;
    if (n === item.line) next = target;
    else if (delta >= 0) next = target.includes("\t") ? `\t${at.text}` : " ".repeat(delta) + at.text;
    else next = removeColumns(at.text, -delta);
    if (next !== at.text) changes.push({ from: at.from, to: at.from + at.text.length, insert: next });
  }
  return keepingText(state, changes);
}

/** Indentation with `n` columns taken from its start (a tab counts as 4). */
function removeColumns(text: string, n: number): string {
  let removed = 0;
  let i = 0;
  while (i < text.length && removed < n) {
    removed += text[i] === "\t" ? 4 : 1;
    i += 1;
  }
  return text.slice(i);
}
