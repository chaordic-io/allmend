// SPDX-License-Identifier: AGPL-3.0-or-later
// A search hit's snippet with its matched words marked (R-3.6.55). The core gives the spans as
// UTF-8 bytes into the snippet; ../../core/spans.ts maps them to the string's UTF-16 offsets. The
// UI reads no markdown and finds no words itself: it only cuts the text where the core says.
import type { ReactNode } from "react";
import { OffsetMap } from "../../core/spans";
import type { Span } from "../../core/types";

/** One run of the snippet: plain text, or a matched word. */
export interface Piece {
  readonly text: string;
  readonly marked: boolean;
}

/**
 * The snippet cut into plain and marked runs, in order. Spans are taken in order of their start;
 * one overlapping the previous one is cut to start after it, and an empty one is dropped, so the
 * runs always join back to the snippet.
 */
export function highlightPieces(snippet: string, highlights: readonly Span[]): Piece[] {
  const map = new OffsetMap(snippet);
  const ranges = highlights.map((span) => map.range(span)).sort((a, b) => a.from - b.from);
  const pieces: Piece[] = [];
  let at = 0;
  for (const { from, to } of ranges) {
    const start = Math.max(from, at);
    if (to <= start) continue;
    if (start > at) pieces.push({ text: snippet.slice(at, start), marked: false });
    pieces.push({ text: snippet.slice(start, to), marked: true });
    at = to;
  }
  if (at < snippet.length || pieces.length === 0) pieces.push({ text: snippet.slice(at), marked: false });
  return pieces;
}

/** The snippet with each matched word in a `<mark>`. */
export function Highlighted({ snippet, highlights }: { readonly snippet: string; readonly highlights: readonly Span[] }): ReactNode {
  return highlightPieces(snippet, highlights).map((piece, i) =>
    piece.marked ? (
      <mark key={i} className="search-hit__mark">
        {piece.text}
      </mark>
    ) : (
      piece.text
    ),
  );
}
