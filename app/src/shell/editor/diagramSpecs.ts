// SPDX-License-Identifier: AGPL-3.0-or-later
// The Mermaid blocks the editor draws (R-3.6.48): fenced code blocks whose info string, as the core
// parsed it, starts with the word `mermaid`. The block and its code's span are the core's; only
// the code inside is tokenised for highlighting (mermaidTokens.ts reads Mermaid, never markdown).
import type { OffsetMap } from "../../core/spans";
import type { CodeBlock } from "../../core/types";
import { firstWord } from "./codeHighlight";
import { mermaidTokens } from "./mermaidTokens";
import type { DecoSpec } from "./specs";

/** Whether the core's info string names a Mermaid block (its first word, as for `query`). */
export function isMermaid(block: CodeBlock): boolean {
  return block.fenced && firstWord(block.info) === "mermaid";
}

/** Each Mermaid block as a diagram, and its code's highlighting for when it is edited. */
export function diagramSpecs(blocks: readonly CodeBlock[], text: string, map: OffsetMap): DecoSpec[] {
  const specs: DecoSpec[] = [];
  for (const block of blocks) {
    if (!isMermaid(block)) continue;
    const { from, to } = map.range(block.span);
    const content = map.range(block.content_span);
    // The diagram reads the core's code, without its lines' container prefixes; the highlighting
    // marks the text as it is in the editor.
    // The block's last line break stays outside, so the widget replaces whole lines.
    specs.push({ type: "diagram", from, to: text[to - 1] === "\n" ? to - 1 : to, code: block.code });
    for (const token of mermaidTokens(text.slice(content.from, content.to))) {
      specs.push({ type: "mark", from: content.from + token.from, to: content.from + token.to, cls: `cm-mermaid-${token.kind}` });
    }
  }
  return specs;
}
