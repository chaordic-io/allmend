// A note's print layout (R-3.6.52): what the live preview shows off the cursor's lines, laid out
// line by line from the same specs (../editor/specs.ts, from the core's parse; E12), so a note
// prints as it reads in the normal view. Nothing here reads markdown: the specs say where each
// line's style, hidden syntax, checkbox, chip, bullet, embed and block is.
import type { LinkRef, Token } from "../../core/types";
import type { DecoSpec } from "../editor/specs";

/** A piece of a line: text with the classes of the marks over it, or what replaces syntax. */
export type PrintPart =
  | { readonly kind: "text"; readonly text: string; readonly classes: readonly string[] }
  /** After a link whose target the line doesn't show (a wiki link's text): the target, printed. */
  | { readonly kind: "target"; readonly target: string }
  | { readonly kind: "checkbox"; readonly checked: boolean }
  | { readonly kind: "chip"; readonly token: Token }
  | { readonly kind: "bullet" }
  | { readonly kind: "embed"; readonly link: LinkRef; readonly alt: string };

/** A block the live preview draws in place of whole lines. */
export type PrintBlock =
  | { readonly kind: "diagram"; readonly code: string }
  | { readonly kind: "code"; readonly code: string; readonly language: string | null }
  | { readonly kind: "query"; readonly query: string };

export type PrintItem = { readonly kind: "line"; readonly classes: readonly string[]; readonly parts: readonly PrintPart[] } | { readonly kind: "block"; readonly block: PrintBlock };

type Replacing = Extract<DecoSpec, { type: "checkbox" | "chip" | "hide" | "delim" | "bullet" | "embed" }>;
type Mark = Extract<DecoSpec, { type: "mark" }>;
type Block = Extract<DecoSpec, { type: "diagram" | "codeblock" | "query" }>;

function blockOf(spec: Block): PrintBlock {
  switch (spec.type) {
    case "diagram":
      return { kind: "diagram", code: spec.code };
    case "codeblock":
      return { kind: "code", code: spec.code, language: spec.language };
    case "query":
      return { kind: "query", query: spec.query };
  }
}

function replacement(spec: Replacing): PrintPart | null {
  switch (spec.type) {
    case "checkbox":
      return { kind: "checkbox", checked: spec.checked };
    case "chip":
      return { kind: "chip", token: spec.token };
    case "bullet":
      return { kind: "bullet" };
    case "embed":
      return { kind: "embed", link: spec.link, alt: spec.alt };
    case "hide":
    case "delim":
      return null;
  }
}

/** One line's parts, from the replacements and marks over `[from, to)`. */
function lineParts(text: string, from: number, to: number, replacing: readonly Replacing[], marks: readonly Mark[]): PrintPart[] {
  // Replacements in order, none starting inside an earlier one (as the live preview keeps them).
  const replaced: Replacing[] = [];
  let until = -1;
  for (const spec of replacing.filter((s) => s.to > from && s.from < to).sort((a, b) => a.from - b.from)) {
    if (spec.from < until) continue;
    replaced.push(spec);
    until = spec.to;
  }
  const here = marks.filter((m) => m.to > from && m.from < to);
  const cuts = new Set<number>([from, to]);
  for (const m of here) cuts.add(Math.max(from, m.from)).add(Math.min(to, m.to));
  for (const r of replaced) cuts.add(Math.max(from, r.from)).add(Math.min(to, r.to));
  const points = [...cuts].sort((a, b) => a - b);
  const parts: PrintPart[] = [];
  for (let i = 0; i + 1 < points.length; i += 1) {
    const start = points[i] ?? from;
    const end = points[i + 1] ?? to;
    const over = replaced.find((r) => r.from <= start && end <= r.to);
    if (over !== undefined) {
      // A replacement shows once, at its start.
      if (over.from === start || start === from) {
        const part = replacement(over);
        if (part !== null) parts.push(part);
      }
    } else {
      const classes = here.filter((m) => m.from <= start && end <= m.to).map((m) => m.cls);
      parts.push({ kind: "text", text: text.slice(start, end), classes });
    }
    // A wiki link with text shows only its text: its target follows it in print.
    for (const m of here) {
      const link = m.link;
      if (m.to !== end || link?.syntax !== "wiki" || link.kind === "embed") continue;
      if (replaced.some((r) => r.type === "delim" && r.from >= m.from && r.to <= m.to)) parts.push({ kind: "target", target: link.target });
    }
  }
  return parts;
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
        if (!blocks.has(spec.from)) blocks.set(spec.from, spec);
        break;
      case "checkbox":
      case "chip":
      case "hide":
      case "delim":
      case "bullet":
      case "embed":
        replacing.push(spec);
        break;
    }
  }
  const items: PrintItem[] = [];
  let at = 0;
  while (at <= text.length) {
    const block = blocks.get(at);
    if (block !== undefined) {
      items.push({ kind: "block", block: blockOf(block) });
      const next = text.indexOf("\n", block.to);
      if (next === -1) break;
      at = next + 1;
      continue;
    }
    const newline = text.indexOf("\n", at);
    const end = newline === -1 ? text.length : newline;
    const lineEnd = text[end - 1] === "\r" ? end - 1 : end;
    items.push({ kind: "line", classes: lineClasses.get(at) ?? [], parts: lineParts(text, at, lineEnd, replacing, marks) });
    if (newline === -1) break;
    at = newline + 1;
  }
  // The file's last line break makes no empty line of its own.
  const last = items.at(-1);
  if (text.endsWith("\n") && last?.kind === "line" && last.parts.length === 0) items.pop();
  return items;
}
