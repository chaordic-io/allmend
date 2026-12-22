// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.52: properties of a note's print layout over generated notes, through the real core's
// parse and the live preview's specs: no visible character lost or duplicated, every replacement
// shown once, and one item per line outside blocks (one per block).
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { buildSpecs, type DecoSpec } from "../editor/specs";
import { printLayout, reflow, type PrintItem } from "./layout";

const LINES = [
  "# Plan",
  "## Sub **bold**",
  "Title",
  "===",
  "",
  "plain text",
  "- [ ] Draft @due(2026-12-01) @id(t-1)",
  "- [x] Done @p(high)",
  "- [ ] **strong** task #tag @remind(2026-12-01 09:00)",
  "- item",
  "  - nested *em*",
  "1. first",
  "2) second",
  "See [[Landing page|the page]] and [[Other]].",
  "[link](https://example.com) and `code` and ~~gone~~",
  "***both*** **open",
  "![[photo.png]]",
  "![[Plan]]",
  "  ![[Plan#Goals]]  ",
  "See ![[Plan]] here.",
  "![alt](https://example.com/x.png)",
  "> quoted **b**",
  "> > deeper",
  "---",
  "```js",
  "let a = 1;",
  "```",
  "```mermaid",
  "graph TD",
  "```query",
  "is:open",
  "    indented code",
  "~~~",
  "| a | **b** |",
  "|:--|--:|",
  "| [[Other]] | c \\| d |",
];

const note = fc
  .tuple(fc.array(fc.constantFrom(...LINES), { maxLength: 16 }), fc.boolean(), fc.boolean())
  .map(([lines, crlf, last]) => {
    const eol = crlf ? "\r\n" : "\n";
    return lines.join(eol) + (last && lines.length > 0 ? eol : "");
  });

type Replacing = Extract<DecoSpec, { type: "checkbox" | "chip" | "hide" | "delim" | "bullet" | "embed" }>;
// A link prints as its chip reads (R-3.6.96): a replacement shown once, like a chip.
const REPLACING = new Set(["checkbox", "chip", "hide", "delim", "bullet", "embed", "link"]);
const SHOWN = new Set(["checkbox", "chip", "bullet", "embed", "link"]);

/** Each source line: its text's start and end (before `\r\n` or `\n`). */
function sourceLines(text: string): { from: number; to: number }[] {
  const out: { from: number; to: number }[] = [];
  let at = 0;
  for (;;) {
    const newline = text.indexOf("\n", at);
    const end = newline === -1 ? text.length : newline;
    out.push({ from: at, to: text[end - 1] === "\r" ? end - 1 : end });
    if (newline === -1) break;
    at = newline + 1;
  }
  // The file's last line break makes no line of its own.
  if (text.endsWith("\n")) out.pop();
  return out;
}

const textOf = (item: Extract<PrintItem, { kind: "line" }>) => item.parts.map((p) => (p.kind === "text" ? p.text : "")).join("");

describe("R-3.6.52, R-3.6.106: the print layout's properties", () => {
  it("prints every line once, with only the hidden and replaced syntax gone, and each block once", () => {
    fc.assert(
      fc.property(note, (text) => {
        const specs = buildSpecs(coreParse("a.md", text), text);
        const items = printLayout(text, specs);
        const blocks = specs.filter((s): s is Extract<DecoSpec, { type: "diagram" | "codeblock" | "query" | "table" | "noteEmbed" }> => s.type === "diagram" || s.type === "codeblock" || s.type === "query" || s.type === "table" || s.type === "noteEmbed");
        const replacing = specs.filter((s): s is Replacing => REPLACING.has(s.type));
        const lines = sourceLines(text);
        const inBlock = (line: { from: number; to: number }) => blocks.some((b) => b.from <= line.from && line.from <= b.to);
        const blockStarts = new Set(blocks.map((b) => b.from));
        // Walk the source: a block's lines make one item, every other line one item of its own.
        const expected: ({ kind: "line"; from: number; to: number } | { kind: "block" })[] = [];
        for (const line of lines) {
          if (blockStarts.has(line.from)) expected.push({ kind: "block" });
          else if (!inBlock(line)) expected.push({ kind: "line", ...line });
        }
        expect(items.map((i) => i.kind)).toEqual(expected.map((e) => e.kind));
        // R-3.6.106: a note embed alone on its line is a block that knows its line.
        const embedLines = lines.flatMap((line, n) => (specs.some((s) => s.type === "noteEmbed" && s.from === line.from) ? [n + 1] : []));
        expect(items.flatMap((i) => (i.kind === "block" && i.block.kind === "noteEmbed" ? [i.block.line] : []))).toEqual(embedLines);
        let shown = 0;
        expected.forEach((e, i) => {
          const item = items[i];
          if (e.kind !== "line" || item?.kind !== "line") return;
          // The line's characters in order, less those a replacement or hidden syntax covers.
          let visible = "";
          for (let at = e.from; at < e.to; at += 1) if (!replacing.some((r) => r.from <= at && at < r.to)) visible += text[at] ?? "";
          expect(textOf(item)).toBe(visible);
          shown += item.parts.filter((p) => SHOWN.has(p.kind)).length;
        });
        // Each checkbox, chip, bullet and embed outside a block prints once.
        const outside = replacing.filter((r) => SHOWN.has(r.type) && !blocks.some((b) => b.from <= r.from && r.from < b.to));
        expect(shown).toBe(outside.length);
      }),
      { numRuns: 300 },
    );
  });
});

describe("R-3.6.168: reflow, a layout for reading (the release notes)", () => {
  const laid = (text: string) => reflow(printLayout(text, buildSpecs(coreParse("r.md", text), text)));
  const textOf = (item: PrintItem) => (item.kind === "line" ? item.parts.map((p) => (p.kind === "text" ? p.text : `<${p.kind}>`)).join("") : `[${item.kind}]`);

  it("joins a paragraph's and a list item's wrapped lines; headings, items and empty lines start their own", () => {
    const text = "# Title\nNot joined to the heading.\nGoes on.\n\n- **One** item\n  goes on\n- [ ] Two\n  goes on too\n\nAfter.\n";
    expect(laid(text).map(textOf)).toEqual(["Title", "Not joined to the heading. Goes on.", "", "<bullet> One item goes on", "<checkbox> Two goes on too", "", "After."]);
    const item = laid(text)[3];
    // The bold keeps its mark across the join.
    expect(item?.kind === "line" && item.parts.some((p) => p.kind === "text" && p.text === "One" && p.classes.includes("cm-strong"))).toBe(true);
  });

  it("numbered items, nested items and whitespace-only lines start their own line", () => {
    const text = "Para one.\n   \nPara two.\n1. One\n2. Two\n- a\n  - b\n  - [ ] c\n  1. d\n";
    const lines = laid(text).map(textOf);
    expect(lines).toEqual(["Para one.", "   ", "Para two.", "1. One", "2. Two", "<bullet> a", "  <bullet> b", "  <checkbox> c", "  1. d"]);
  });

  it("keeps every word, block, bullet and checkbox, in order, over any note", () => {
    const word = fc.stringMatching(/^[a-z]{1,6}$/);
    const line = fc.oneof(
      fc.array(word, { minLength: 1, maxLength: 4 }).map((w) => w.join(" ")),
      word.map((w) => `- ${w}`),
      word.map((w) => `- [x] ${w}`),
      word.map((w) => `  ${w}`),
      word.map((w) => `1. ${w}`),
      word.map((w) => `  - ${w}`),
      word.map((w) => `  - [ ] ${w}`),
      fc.constantFrom(" ", "   ", "\t"),
      word.map((w) => `## ${w}`),
      word.map((w) => `**${w}** ${w}`),
      fc.constant(""),
      fc.constant("```\ncode\n```"),
    );
    fc.assert(
      fc.property(fc.array(line, { maxLength: 12 }), (lines) => {
        const text = lines.join("\n");
        const before = printLayout(text, buildSpecs(coreParse("r.md", text), text));
        const after = reflow(before);
        const words = (items: readonly PrintItem[]) => items.map(textOf).join(" ").split(/\s+/).filter((w) => w !== "");
        expect(words(after)).toEqual(words(before));
        expect(after.length).toBeLessThanOrEqual(before.length);
        // Reading it twice changes nothing more.
        expect(reflow(after)).toEqual(after);
      }),
    );
  });
});
