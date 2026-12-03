// SPDX-License-Identifier: AGPL-3.0-or-later
// A line's inline pieces as the live view shows them off the cursor's lines (R-3.6.49): text with
// the classes of the marks over it, and what replaces syntax (a checkbox, a chip, a bullet, an
// embed; hidden delimiters left out). Built only from the specs (./specs.ts, from the core's
// parse; E12): print lays out each line with it (R-3.6.52), and a table's widget each cell
// (R-3.6.65).
import type { LinkRef, Token } from "../../core/types";
import type { DecoSpec } from "./specs";

/** A piece of a line: text with the classes of the marks over it, or what replaces syntax. */
export type InlinePart =
  /**
   * With `positioned` (a table's cells): `from`, where the text starts in the note (UTF-16), and
   * `link`, the link it is part of, if any.
   */
  | { readonly kind: "text"; readonly text: string; readonly classes: readonly string[]; readonly from?: number; readonly link?: LinkRef }
  /** After a link whose target the line doesn't show (a wiki link's text): the target, printed. */
  | { readonly kind: "target"; readonly target: string }
  | { readonly kind: "checkbox"; readonly checked: boolean }
  | { readonly kind: "chip"; readonly token: Token }
  | { readonly kind: "bullet" }
  | { readonly kind: "embed"; readonly link: LinkRef; readonly alt: string }
  /** A link to a note, task or web address: a chip (R-3.6.96), its text in print. `from` (positioned): where it starts. */
  | { readonly kind: "link"; readonly link: LinkRef; readonly heading: string | null; readonly text: string | null; readonly from?: number }
  /** A formula in the line (R-3.6.102): drawn by KaTeX, its source if it can't be. */
  | { readonly kind: "math"; readonly tex: string; readonly source: string; readonly display: boolean };

/** What replaces syntax in a line. */
export type Replacing = Extract<DecoSpec, { type: "checkbox" | "chip" | "hide" | "delim" | "bullet" | "embed" | "link" | "math" }>;
/** A style or a link over text. */
export type Mark = Extract<DecoSpec, { type: "mark" }>;

function replacement(spec: Replacing): InlinePart | null {
  switch (spec.type) {
    case "checkbox":
      return { kind: "checkbox", checked: spec.checked };
    case "chip":
      return { kind: "chip", token: spec.token };
    case "bullet":
      return { kind: "bullet" };
    case "embed":
      return { kind: "embed", link: spec.link, alt: spec.alt };
    case "link":
      return { kind: "link", link: spec.link, heading: spec.heading, text: spec.text };
    case "math":
      return { kind: "math", tex: spec.tex, source: spec.source, display: spec.display };
    case "hide":
    case "delim":
      return null;
  }
}

/**
 * One line's (or table cell's) parts, from the replacements and marks over `[from, to)`;
 * `positioned`: each text part says where it starts and the link it is part of.
 */
export function lineParts(text: string, from: number, to: number, replacing: readonly Replacing[], marks: readonly Mark[], positioned = false): InlinePart[] {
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
  const parts: InlinePart[] = [];
  for (let i = 0; i + 1 < points.length; i += 1) {
    const start = points[i] ?? from;
    const end = points[i + 1] ?? to;
    const over = replaced.find((r) => r.from <= start && end <= r.to);
    if (over !== undefined) {
      // A replacement shows once, at its start.
      if (over.from === start || start === from) {
        const part = replacement(over);
        if (part !== null) parts.push(part.kind === "link" && positioned ? { ...part, from: over.from } : part);
      }
    } else {
      const over = here.filter((m) => m.from <= start && end <= m.to);
      const link = over.find((m) => m.link !== undefined)?.link;
      const classes = over.map((m) => m.cls);
      parts.push({ kind: "text", text: text.slice(start, end), classes, ...(positioned ? { from: start, ...(link === undefined ? {} : { link }) } : {}) });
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
