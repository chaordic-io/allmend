// SPDX-License-Identifier: AGPL-3.0-or-later
// A note's print layout (R-3.6.52): what the live preview shows off the cursor's lines, laid out
// line by line from the same specs (../editor/specs.ts, from the core's parse; E12), so a note
// prints as it reads in the normal view. Nothing here reads markdown: the specs say where each
// line's style, hidden syntax, checkbox, chip, bullet, embed and block is.
import { lineParts, type InlinePart, type Mark, type Replacing } from "../editor/inlineParts";
import type { DecoSpec } from "../editor/specs";
import type { Alignment, LinkRef, StatsBlock } from "../../core/types";

/** A piece of a printed line (../editor/inlineParts.ts). */
export type PrintPart = InlinePart;

/** A block the live preview draws in place of whole lines. */
export type PrintBlock =
  | { readonly kind: "diagram"; readonly code: string }
  | { readonly kind: "code"; readonly code: string; readonly language: string | null }
  | { readonly kind: "query"; readonly query: string }
  /** A `stats` block's numbers (R-3.6.131). */
  | { readonly kind: "stats"; readonly block: StatsBlock }
  /** Display math alone on its lines (R-3.6.102). */
  | { readonly kind: "math"; readonly tex: string; readonly source: string }
  /**
   * A note embed alone on its line (R-3.6.106), drawn as the note; `line` is its line in the
   * text (1-based), where an embedding note's answer has what it draws.
   */
  | { readonly kind: "noteEmbed"; readonly link: LinkRef; readonly heading: string | null; readonly text: string | null; readonly line: number }
  /** A pipe table as a grid (R-3.6.65): `rows[0]` is the header; each cell its parts. */
  | { readonly kind: "table"; readonly alignments: readonly Alignment[]; readonly rows: readonly (readonly (readonly PrintPart[])[])[] };

export type PrintItem = { readonly kind: "line"; readonly classes: readonly string[]; readonly parts: readonly PrintPart[] } | { readonly kind: "block"; readonly block: PrintBlock };

type Block = Extract<DecoSpec, { type: "diagram" | "codeblock" | "query" | "stats" | "table" | "math" | "noteEmbed" }>;

function blockOf(spec: Block, line: number): PrintBlock {
  switch (spec.type) {
    case "noteEmbed":
      return { kind: "noteEmbed", link: spec.link, heading: spec.heading, text: spec.text, line };
    case "diagram":
      return { kind: "diagram", code: spec.code };
    case "codeblock":
      return { kind: "code", code: spec.code, language: spec.language };
    case "query":
      return { kind: "query", query: spec.query };
    case "stats":
      return { kind: "stats", block: spec.block };
    case "table":
      return { kind: "table", alignments: spec.alignments, rows: spec.rows.map((row) => row.map((cell) => cell.parts)) };
    case "math":
      return { kind: "math", tex: spec.tex, source: spec.source };
  }
}

/** The note's print layout: each line as the live preview shows it off the cursor, blocks drawn. */
export function printLayout(text: string, specs: readonly DecoSpec[]): PrintItem[] {
  const lineClasses = new Map<number, string[]>();
  const blocks = new Map<number, Block>();
  const replacing: Replacing[] = [];
  const marks: Mark[] = [];
  for (const spec of specs) {
    switch (spec.type) {
      case "line":
        lineClasses.set(spec.from, [...(lineClasses.get(spec.from) ?? []), ...spec.cls.split(" ")]);
        break;
      case "mark":
        marks.push(spec);
        break;
      case "diagram":
      case "codeblock":
      case "query":
      case "stats":
      case "table":
      case "noteEmbed":
        if (!blocks.has(spec.from)) blocks.set(spec.from, spec);
        break;
      case "checkbox":
      case "chip":
      case "hide":
      case "delim":
      case "bullet":
      case "embed":
      case "link":
        replacing.push(spec);
        break;
      case "math":
        if (!spec.block) replacing.push(spec);
        else if (!blocks.has(spec.from)) blocks.set(spec.from, spec);
        break;
    }
  }
  const items: PrintItem[] = [];
  let at = 0;
  let line = 1;
  while (at <= text.length) {
    const block = blocks.get(at);
    if (block !== undefined) {
      items.push({ kind: "block", block: blockOf(block, line) });
      const next = text.indexOf("\n", block.to);
      if (next === -1) break;
      for (let i = text.indexOf("\n", at); i !== -1 && i <= next; i = text.indexOf("\n", i + 1)) line += 1;
      at = next + 1;
      continue;
    }
    const newline = text.indexOf("\n", at);
    const end = newline === -1 ? text.length : newline;
    const lineEnd = text[end - 1] === "\r" ? end - 1 : end;
    items.push({ kind: "line", classes: lineClasses.get(at) ?? [], parts: lineParts(text, at, lineEnd, replacing, marks) });
    if (newline === -1) break;
    at = newline + 1;
    line += 1;
  }
  // The file's last line break makes no empty line of its own.
  const last = items.at(-1);
  if (text.endsWith("\n") && last?.kind === "line" && last.parts.length === 0) items.pop();
  return items;
}

/** A line's first part after its indentation, or undefined when the line is empty or only whitespace. */
function firstContent(parts: readonly PrintPart[]): PrintPart | undefined {
  return parts.find((p) => p.kind !== "text" || p.text.trim() !== "");
}

/** Whether a line item goes on from the line before it in {@link reflow}: plain text, no mark of its own at its start (a bullet, a checkbox or a list number, indented or not). */
function continues(item: PrintItem): item is Extract<PrintItem, { kind: "line" }> {
  if (item.kind !== "line" || item.classes.length > 0) return false;
  const first = firstContent(item.parts);
  if (first === undefined) return false;
  if (first.kind === "bullet" || first.kind === "checkbox") return false;
  return !(first.kind === "text" && first.classes.includes("cm-list-number"));
}

/** Whether a line item takes the next plain line onto its own in {@link reflow}: an empty or whitespace-only line, a heading or a rule doesn't. */
function takesMore(item: PrintItem | undefined): item is Extract<PrintItem, { kind: "line" }> {
  return item?.kind === "line" && firstContent(item.parts) !== undefined && !item.classes.some((c) => c === "cm-heading" || c === "cm-rule");
}

/**
 * A layout for reading rather than editing (the release notes in the update offer, R-3.6.168): a
 * plain line that goes on from a line of text (a paragraph's or a list item's next line, which the
 * editor shows as written) joins it with a space, as a soft line break reads, so text wrapped in
 * its file wraps to the box instead. Headings, list items, checkboxes, blocks and empty lines start
 * their own; nothing else changes.
 */
export function reflow(items: readonly PrintItem[]): PrintItem[] {
  const out: PrintItem[] = [];
  for (const item of items) {
    const last = out.at(-1);
    if (!continues(item) || !takesMore(last)) {
      out.push(item);
      continue;
    }
    const [first, ...rest] = item.parts;
    const lead: PrintPart[] = first?.kind === "text" ? (first.text.trimStart() === "" ? [] : [{ ...first, text: first.text.trimStart() }]) : first === undefined ? [] : [first];
    out[out.length - 1] = { ...last, parts: [...last.parts, { kind: "text", text: " ", classes: [] }, ...lead, ...rest] };
  }
  return out;
}
