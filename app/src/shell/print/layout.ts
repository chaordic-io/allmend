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
