// SPDX-License-Identifier: AGPL-3.0-or-later
// Syntax highlighting for a Mermaid block's code while it is edited (R-3.6.48). This reads Mermaid,
// not markdown: the block itself, and where its code starts and ends, come from the core's parse
// (specs.ts). A small scanner, line by line, in the spirit of a CodeMirror StreamParser: comments,
// strings, keywords, arrows and brackets; everything else stays plain.

export type MermaidTokenKind = "comment" | "string" | "keyword" | "arrow" | "bracket";

export interface MermaidToken {
  /** UTF-16 offsets into the code. */
  readonly from: number;
  readonly to: number;
  readonly kind: MermaidTokenKind;
}

/** Diagram types and the words that structure them. */
const KEYWORDS = new Set([
  "graph",
  "flowchart",
  "sequenceDiagram",
  "classDiagram",
  "stateDiagram",
  "stateDiagram-v2",
  "erDiagram",
  "gantt",
  "pie",
  "journey",
  "gitGraph",
  "mindmap",
  "timeline",
  "quadrantChart",
  "requirementDiagram",
  "sankey-beta",
  "xychart-beta",
  "block-beta",
  "subgraph",
  "end",
  "participant",
  "actor",
  "note",
  "Note",
  "over",
  "loop",
  "alt",
  "else",
  "opt",
  "par",
  "and",
  "rect",
  "critical",
  "break",
  "activate",
  "deactivate",
  "autonumber",
  "class",
  "classDef",
  "style",
  "linkStyle",
  "click",
  "direction",
  "title",
  "section",
  "dateFormat",
  "axisFormat",
  "state",
  "TD",
  "TB",
  "BT",
  "RL",
  "LR",
]);

/** A run of arrow and line characters: `-->`, `->>`, `-.->`, `==>`, `--x`, `<-->`, `|>`… */
const ARROW = /^(?:<|[ox](?=[-=.]))?[-=.]{2,}[>x)o]{0,2}|^(?:<<?|[-=.])*-[>)x]{1,2}|^\|>/;
const WORD = /^[A-Za-z]\w*(?:-[A-Za-z0-9]\w*)*/;
const BRACKETS = "[](){}";

/** The tokens of one line of code starting at `offset`. */
function scanLine(line: string, offset: number, out: MermaidToken[]): void {
  let at = 0;
  while (at < line.length) {
    const rest = line.slice(at);
    const ch = line.charAt(at);
    if (rest.startsWith("%%")) {
      out.push({ from: offset + at, to: offset + line.length, kind: "comment" });
      return;
    }
    if (ch === '"') {
      const close = line.indexOf('"', at + 1);
      const end = close === -1 ? line.length : close + 1;
      out.push({ from: offset + at, to: offset + end, kind: "string" });
      at = end;
      continue;
    }
    const arrow = ARROW.exec(rest);
    if (arrow !== null && arrow[0].length > 1) {
      out.push({ from: offset + at, to: offset + at + arrow[0].length, kind: "arrow" });
      at += arrow[0].length;
      continue;
    }
    const word = WORD.exec(rest);
    if (word !== null) {
      if (KEYWORDS.has(word[0])) out.push({ from: offset + at, to: offset + at + word[0].length, kind: "keyword" });
      at += word[0].length;
      continue;
    }
    if (BRACKETS.includes(ch)) out.push({ from: offset + at, to: offset + at + 1, kind: "bracket" });
    at += 1;
  }
}

/** The tokens of a Mermaid diagram's code, in order, never overlapping. */
export function mermaidTokens(code: string): MermaidToken[] {
  const out: MermaidToken[] = [];
  let offset = 0;
  for (const line of code.split("\n")) {
    scanLine(line, offset, out);
    offset += line.length + 1;
  }
  return out;
}
