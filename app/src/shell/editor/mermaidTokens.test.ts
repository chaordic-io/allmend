// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { mermaidTokens } from "./mermaidTokens";

const words = (code: string) => mermaidTokens(code).map((t) => [code.slice(t.from, t.to), t.kind]);

describe("R-3.6.48: Mermaid code highlighting", () => {
  it("marks keywords, arrows, strings, brackets and comments", () => {
    expect(words('graph TD\n  A["Start"] --> B{ok?}\n  %% a note\n  B -.-> C')).toEqual([
      ["graph", "keyword"],
      ["TD", "keyword"],
      ["[", "bracket"],
      ['"Start"', "string"],
      ["]", "bracket"],
      ["-->", "arrow"],
      ["{", "bracket"],
      ["}", "bracket"],
      ["%% a note", "comment"],
      ["-.->", "arrow"],
    ]);
  });

  it("reads sequence diagrams' arrows and words", () => {
    expect(words("sequenceDiagram\n  Alice->>Bob: Hi\n  loop Every minute\n  end")).toEqual([
      ["sequenceDiagram", "keyword"],
      ["->>", "arrow"],
      ["loop", "keyword"],
      ["end", "keyword"],
    ]);
  });

  it("leaves an unclosed string to the end of its line only", () => {
    expect(words('A["open\nB')).toEqual([
      ["[", "bracket"],
      ['"open', "string"],
    ]);
  });

  it("gives tokens in order, inside the code, never overlapping, for any text", () => {
    fc.assert(
      fc.property(fc.string({ unit: fc.constantFrom("a", "B", "-", ">", ".", "=", "x", "o", '"', "%", "[", "]", " ", "\n", "|", "<", "é", "end", "graph") }), (code) => {
        let last = 0;
        for (const token of mermaidTokens(code)) {
          expect(token.from).toBeGreaterThanOrEqual(last);
          expect(token.to).toBeGreaterThan(token.from);
          expect(token.to).toBeLessThanOrEqual(code.length);
          last = token.to;
        }
      }),
    );
  });
});
