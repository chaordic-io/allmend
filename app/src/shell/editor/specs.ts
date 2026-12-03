// SPDX-License-Identifier: AGPL-3.0-or-later
// What the editor decorates, derived only from the core's parse (format `ParsedNote` spans,
// E12): headings, tasks' checkboxes, tokens as chips (`@id` hidden), links, tags, code and
// `query` blocks. Positions are converted from the core's UTF-8 bytes to the editor's UTF-16.
import { OffsetMap } from "../../core/spans";
import type { Alignment, InlineKind, LinkRef, ParsedNote, StatsBlock, Token } from "../../core/types";
import { fileNameOf, isFileTarget } from "../attachments/files";
import { languageOf } from "./codeHighlight";
import { diagramSpecs, isMermaid } from "./diagramSpecs";
import { lineParts, type InlinePart, type Mark, type Replacing } from "./inlineParts";

/**
 * A table cell (R-3.6.65): its text's range and its parts as the live view shows them (text parts
 * positioned), every offset counted from the table's start, so the spec maps with its table.
 */
export interface TableCellSpec {
  readonly from: number;
  readonly to: number;
  readonly parts: readonly InlinePart[];
}

export type DecoSpec =
  | { readonly type: "line"; readonly from: number; readonly cls: string }
  | { readonly type: "mark"; readonly from: number; readonly to: number; readonly cls: string; readonly target?: string; readonly link?: LinkRef }
  | { readonly type: "checkbox"; readonly from: number; readonly to: number; readonly checked: boolean; readonly task: number }
  | { readonly type: "chip"; readonly from: number; readonly to: number; readonly token: Token }
  | { readonly type: "hide"; readonly from: number; readonly to: number }
  /**
   * Syntax hidden off the cursor's lines: an inline style's delimiter (`**`, `` ` ``, R-3.6.49),
   * and the brackets and target around a wiki link's text (`[[Note|` and `]]`, R-3.1.23).
   */
  | { readonly type: "delim"; readonly from: number; readonly to: number }
  /**
   * A link to a note, task or web address: a chip off the cursor, its syntax when the cursor is
   * inside or beside it (R-3.6.96). Its `mark` spec styles the syntax then.
   */
  | { readonly type: "link"; readonly from: number; readonly to: number; readonly link: LinkRef; readonly heading: string | null; readonly text: string | null }
  /** A plain list item's marker, shown as a bullet. */
  | { readonly type: "bullet"; readonly from: number; readonly to: number }
  | { readonly type: "query"; readonly from: number; readonly to: number; readonly query: string }
  /** A `stats` block (R-3.1.85): drawn off the cursor's lines as its numbers, read-only (R-3.6.131). */
  | { readonly type: "stats"; readonly from: number; readonly to: number; readonly block: StatsBlock }
  /**
   * An embed of a note alone on its line (`![[Note]]`, `![[Note#Heading]]`, R-3.6.106): drawn off
   * the cursor's line as the note, read-only; `from`/`to` its line. One inside a sentence is a
   * `link` spec, a chip (notes-round §Q11).
   */
  | { readonly type: "noteEmbed"; readonly from: number; readonly to: number; readonly link: LinkRef; readonly heading: string | null; readonly text: string | null }
  /** An embed of a file that is not a note: shown as the image or a card (R-3.6.36). */
  | { readonly type: "embed"; readonly from: number; readonly to: number; readonly link: LinkRef; readonly alt: string }
  /** A Mermaid block: drawn as the diagram off the cursor's lines (R-3.6.48). */
  | { readonly type: "diagram"; readonly from: number; readonly to: number; readonly code: string }
  /**
   * A code block that is neither a query nor a diagram: drawn off the cursor's lines as a code
   * block (R-3.6.53). `language`: the info string's first word; `infoFrom`, for a fenced block,
   * where its info string starts, counted from `from` (the language picker rewrites from there to
   * the end of the opening fence's line).
   */
  | { readonly type: "codeblock"; readonly from: number; readonly to: number; readonly code: string; readonly language: string | null; readonly infoFrom: number | null }
  /**
   * A formula (R-3.1.73), drawn by KaTeX (R-3.6.102): `tex` between its dollars, `source` as typed.
   * `block`: display math alone on its lines, drawn centred in their place off the cursor's lines
   * (`from`/`to` the lines); else drawn in the line, its source showing when the cursor is inside
   * or beside it, as a link's chip unfolds.
   */
  | { readonly type: "math"; readonly from: number; readonly to: number; readonly tex: string; readonly source: string; readonly display: boolean; readonly block: boolean }
  /** A pipe table (R-3.1.69): drawn off the cursor's lines as a grid (R-3.6.65); `rows[0]` is the header. */
  | { readonly type: "table"; readonly from: number; readonly to: number; readonly alignments: readonly Alignment[]; readonly rows: readonly (readonly TableCellSpec[])[] };

/** Where each line in `[from, to)` starts (UTF-16 offsets). Reads line breaks only. */
function lineStarts(text: string, from: number, to: number): number[] {
  const starts = [from];
  for (let i = text.indexOf("\n", from); i !== -1 && i + 1 < to; i = text.indexOf("\n", i + 1)) starts.push(i + 1);
  return starts;
}

const STYLE_CLASSES: Readonly<Record<InlineKind, string>> = { strong: "cm-strong", emphasis: "cm-em", strikethrough: "cm-strike", code: "cm-inline-code" };

/** Tokens the editor hides: the stable id is for agents and tools, not people (06 "Notes"). */
const HIDDEN_TOKENS = new Set(["id"]);

export function buildSpecs(parsed: ParsedNote, text: string): DecoSpec[] {
  const map = new OffsetMap(text);
  const specs: DecoSpec[] = [];
  if (parsed.frontmatter !== null) {
    const { from, to } = map.range(parsed.frontmatter.span);
    for (const start of lineStarts(text, from, to)) specs.push({ type: "line", from: start, cls: "cm-frontmatter" });
  }
  for (const heading of parsed.headings) {
    const { from } = map.range(heading.span);
    specs.push({ type: "line", from, cls: `cm-heading cm-heading-${String(Math.min(Math.max(heading.level, 1), 6))}` });
  }
  // Query and stats blocks draw as their widgets, not as code (R-3.6.19, R-3.6.131).
  const queryStarts = new Set([...parsed.query_blocks, ...parsed.stats_blocks].map((q) => q.span.start));
  for (const block of parsed.code_blocks) {
    if (queryStarts.has(block.span.start)) continue;
    const { from, to } = map.range(block.span);
    for (const start of lineStarts(text, from, to)) specs.push({ type: "line", from: start, cls: "cm-code" });
  }
  for (const block of parsed.query_blocks) {
    const { from, to } = map.range(block.span);
    // The block's last line break stays outside, so the widget replaces whole lines.
    const end = text[to - 1] === "\n" ? to - 1 : to;
    specs.push({ type: "query", from, to: end, query: block.query });
  }
  for (const block of parsed.stats_blocks) {
    const { from, to } = map.range(block.span);
    specs.push({ type: "stats", from, to: text[to - 1] === "\n" ? to - 1 : to, block });
  }
  specs.push(...diagramSpecs(parsed.code_blocks, text, map));
  for (const block of parsed.code_blocks) {
    if (queryStarts.has(block.span.start) || isMermaid(block)) continue;
    const { from, to } = map.range(block.span);
    const open = block.fence_spans?.[0];
    specs.push({
      type: "codeblock",
      from,
      // The block's last line break stays outside, so the widget replaces whole lines.
      to: text[to - 1] === "\n" ? to - 1 : to,
      // The core's code, not the span's text: the span holds the container prefixes of the
      // code's later lines (indentation, `>` markers, a list item's indent).
      code: block.code.replace(/\n$/, ""),
      language: languageOf(block.info),
      infoFrom: open === undefined ? null : map.range(open).to - from,
    });
  }
  // Block quotes (R-3.1.64): each line by how deep it is quoted; its `>` markers hide like other
  // syntax. Thematic breaks draw as a rule, their text hidden off the cursor's line.
  const depth = new Map<number, number>();
  for (const block of parsed.blocks ?? []) {
    const { from, to } = map.range(block.span);
    if (block.kind === "table") {
      // A cell's `\|` shows as `|` (R-3.1.69): its backslash goes, as other syntax does.
      for (const escape of block.table?.escapes ?? []) specs.push({ type: "delim", ...map.range(escape) });
      continue;
    }
    if (block.kind === "rule") {
      const end = text[to - 1] === "\n" ? to - 1 : to;
      specs.push({ type: "line", from, cls: "cm-rule" }, { type: "delim", from, to: text[end - 1] === "\r" ? end - 1 : end });
      continue;
    }
    for (const start of lineStarts(text, from, to)) depth.set(start, (depth.get(start) ?? 0) + 1);
  }
  for (const [start, n] of depth) specs.push({ type: "line", from: start, cls: `cm-quote cm-quote-${String(Math.min(n, 3))}` });
  // Markers the live preview hides (06: syntax shows only on the line being edited).
  for (const heading of parsed.headings) {
    const { from, to } = map.range(heading.marker_span);
    // The space after a `#` run goes with it.
    specs.push({ type: "hide", from, to: text[to] === " " ? to + 1 : to });
  }
  for (const block of parsed.code_blocks) {
    if (queryStarts.has(block.span.start)) continue;
    for (const fence of block.fence_spans ?? []) {
      const { from, to } = map.range(fence);
      specs.push({ type: "mark", from, to, cls: "cm-syntax" });
    }
  }
  for (const marker of parsed.quote_markers ?? []) {
    const { from, to } = map.range(marker);
    // The space after a `>` goes with it, as after a heading's `#` run.
    specs.push({ type: "delim", from, to: text[to] === " " ? to + 1 : to });
  }
  for (const item of parsed.list_items) {
    const task = item.task === null ? undefined : parsed.tasks[item.task];
    const marker = map.range(item.marker_span);
    if (task !== undefined && item.task !== null && item.checkbox_span !== undefined) {
      // A task's `- ` goes; its box becomes a clickable checkbox.
      specs.push({ type: "hide", from: marker.from, to: text[marker.to] === " " ? marker.to + 1 : marker.to });
      const { from, to } = map.range(item.checkbox_span);
      specs.push({ type: "checkbox", from, to, checked: task.status !== "open", task: item.task });
    } else if (/[0-9]/.test(text[marker.from] ?? "")) {
      // A numbered item keeps its number (`1.`, `2)`): only a bullet's marker becomes a dot.
      specs.push({ type: "mark", from: marker.from, to: marker.to, cls: "cm-list-number" });
    } else {
      specs.push({ type: "bullet", from: marker.from, to: marker.to });
    }
  }
  parsed.tasks.forEach((task) => {
    if (task.status !== "open") {
      const { from, to } = map.range(task.location.line_span);
      specs.push({ type: "mark", from, to, cls: "cm-task-done" });
    }
    for (const token of task.tokens) {
      const { from, to } = map.range(token.span);
      specs.push(HIDDEN_TOKENS.has(token.key) ? { type: "hide", from, to } : { type: "chip", from, to, token });
    }
  });
  // A table's lines are its rows, also one without a `|` (an embed's line right under a table):
  // nothing in them is a block of its own, so the table draws them (R-3.1.69, R-3.6.106).
  const tables = (parsed.blocks ?? []).filter((b) => b.kind === "table").map((b) => map.range(b.span));
  const inTable = (at: number) => tables.some((t) => t.from <= at && at < t.to);
  for (const link of parsed.links) {
    const { from, to } = map.range(link.span);
    const ref = { kind: link.kind, syntax: link.syntax, target: link.target };
    specs.push({ type: "mark", from, to, cls: "cm-link", target: link.target, link: ref });
    // A link to a note, task or web address is a chip off the cursor (R-3.6.96): its text, else
    // what it points at; a file's embed keeps its drawing (R-3.6.36); a note's embed alone on its
    // line draws the note (R-3.6.106), one inside a sentence is a chip.
    const noteEmbed = link.kind === "embed" && !isFileTarget(link.target);
    if ((link.kind !== "embed" || noteEmbed) && link.image !== true) {
      const own = link.text?.trim();
      const shown = own === undefined || own === "" ? null : own;
      const line = noteEmbed && !inTable(from) ? aloneOnLine(text, from, to) : null;
      specs.push(line === null ? { type: "link", from, to, link: ref, heading: link.heading ?? null, text: shown } : { type: "noteEmbed", ...line, link: ref, heading: link.heading ?? null, text: shown });
    }
    // A remote image shows as a link to it, never loaded (R-3.6.36).
    if ((link.kind === "embed" && isFileTarget(link.target)) || (link.kind === "external" && link.image === true)) {
      const text = link.text?.trim() ?? "";
      specs.push({ type: "embed", from, to, link: ref, alt: text === "" ? fileNameOf(link.target) : text });
    }
  }
  // Inline styles (R-3.1.63): the text styled, the delimiters hidden like other markers.
  for (const style of parsed.inline_styles ?? []) {
    const { from, to } = map.range(style.span);
    specs.push({ type: "mark", from, to, cls: STYLE_CLASSES[style.kind] });
    for (const delimiter of [style.open_span, style.close_span]) {
      const range = map.range(delimiter);
      specs.push({ type: "delim", from: range.from, to: range.to });
    }
  }
  for (const tag of parsed.tags) {
    const { from, to } = map.range(tag.span);
    specs.push({ type: "mark", from, to, cls: "cm-tag", target: tag.tag });
  }
  specs.push(...mathSpecs(parsed, text, map));
  specs.push(...tableSpecs(parsed, text, map, specs));
  return specs;
}

/**
 * The line `[from, to)` stands alone on, white space around it allowed: that line's range (its
 * `\r` outside, as a block's line break is); null when anything else is on the line.
 */
export function aloneOnLine(text: string, from: number, to: number): { readonly from: number; readonly to: number } | null {
  const lineFrom = text.lastIndexOf("\n", from - 1) + 1;
  const newline = text.indexOf("\n", to);
  const lineTo = newline === -1 ? text.length : newline;
  if (text.slice(lineFrom, from).trim() !== "" || text.slice(to, lineTo).trim() !== "") return null;
  return { from: lineFrom, to: text[lineTo - 1] === "\r" ? lineTo - 1 : lineTo };
}

/** Each formula (R-3.1.73): its source styled while it shows, and the formula drawn (R-3.6.102). */
function mathSpecs(parsed: ParsedNote, text: string, map: OffsetMap): DecoSpec[] {
  const out: DecoSpec[] = [];
  for (const math of parsed.math ?? []) {
    const { from, to } = map.range(math.span);
    // Display math with nothing else on its lines is a block in their place (a CRLF line's
    // `\r` stays outside, as a block's last line break does).
    const line = math.display ? aloneOnLine(text, from, to) : null;
    out.push({ type: "mark", from, to, cls: "cm-math-source" });
    out.push({
      type: "math",
      from: line?.from ?? from,
      to: line?.to ?? to,
      // The core's TeX: a quote's `> ` markers are not part of the formula (R-3.1.73).
      tex: math.tex,
      source: text.slice(from, to),
      display: math.display,
      block: line !== null,
    });
  }
  return out;
}

/** Each table (R-3.1.69) as a grid spec, its cells' parts from the marks and hidden syntax in them. */
function tableSpecs(parsed: ParsedNote, text: string, map: OffsetMap, specs: readonly DecoSpec[]): DecoSpec[] {
  const out: DecoSpec[] = [];
  for (const block of parsed.blocks ?? []) {
    if (block.table === undefined) continue;
    const { from, to } = map.range(block.span);
    const inside = (s: DecoSpec) => s.type !== "line" && s.from < to && s.to > from;
    const replacing = specs.filter((s): s is Replacing => inside(s) && (s.type === "delim" || s.type === "hide" || s.type === "embed" || s.type === "link" || (s.type === "math" && !s.block)));
    const marks = specs.filter((s): s is Mark => inside(s) && s.type === "mark");
    const rows = block.table.rows.map((row) =>
      row.cells.map((cell) => {
        const range = map.range(cell);
        const parts = lineParts(text, range.from, range.to, replacing, marks, true).map((part) =>
          (part.kind === "text" || part.kind === "link") && part.from !== undefined ? { ...part, from: part.from - from } : part,
        );
        return { from: range.from - from, to: range.to - from, parts };
      }),
    );
    // The block's last line break stays outside, so the widget replaces whole lines.
    out.push({ type: "table", from, to: text[to - 1] === "\n" ? to - 1 : to, alignments: block.table.alignments, rows });
  }
  return out;
}

/** The task's `@id`, so an op can address it even after lines moved. */
export function taskId(parsed: ParsedNote, index: number): string | null {
  return parsed.tasks[index]?.tokens.find((t) => t.key === "id")?.value ?? null;
}
