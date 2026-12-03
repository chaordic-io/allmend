// SPDX-License-Identifier: AGPL-3.0-or-later
import { render } from "@testing-library/react";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { OffsetMap } from "../../core/spans";
import type { Span } from "../../core/types";
import { Highlighted, highlightPieces } from "./highlight";

/** The UTF-8 byte span of `word` in `text` (the core's offsets). */
function bytes(text: string, word: string): Span {
  const at = text.indexOf(word);
  const map = new OffsetMap(text);
  return { start: map.toByte(at), end: map.toByte(at + word.length) };
}

describe("R-3.6.55: a hit's matched words, highlighted", () => {
  it("marks the words at the core's byte spans, also after non-ASCII text", () => {
    const snippet = "Größe der Übersicht für Café 🎉 grüße";
    const { container } = render(
      <p>
        <Highlighted snippet={snippet} highlights={[bytes(snippet, "Übersicht"), bytes(snippet, "grüße")]} />
      </p>,
    );
    expect([...container.querySelectorAll("mark")].map((m) => m.textContent)).toEqual(["Übersicht", "grüße"]);
    expect(container.textContent).toBe(snippet);
  });

  it("takes spans in any order, drops empty ones and cuts overlapping ones", () => {
    const text = "alpha beta gamma";
    expect(highlightPieces(text, [{ start: 11, end: 16 }, { start: 0, end: 5 }, { start: 6, end: 6 }, { start: 3, end: 8 }])).toEqual([
      { text: "alpha", marked: true },
      { text: " be", marked: true },
      { text: "ta ", marked: false },
      { text: "gamma", marked: true },
    ]);
    expect(highlightPieces("", [])).toEqual([{ text: "", marked: false }]);
  });

  it("never splits a character and always joins back to the snippet, whatever the spans", () => {
    fc.assert(
      fc.property(fc.string({ unit: "grapheme", maxLength: 30 }), fc.array(fc.record({ start: fc.nat(120), end: fc.nat(120) }), { maxLength: 6 }), (snippet, spans) => {
        const pieces = highlightPieces(snippet, spans);
        expect(pieces.map((p) => p.text).join("")).toBe(snippet);
        // No piece starts or ends inside a surrogate pair.
        for (const piece of pieces) expect(piece.text).not.toMatch(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/);
      }),
    );
  });
});
