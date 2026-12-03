// SPDX-License-Identifier: AGPL-3.0-or-later
// The core's spans are UTF-8 byte offsets (crates/vault-core/src/model/mod.rs `Span`); the DOM
// and CodeMirror count UTF-16 code units. This converts between them for one text. It reads no
// markdown: it only counts bytes per character.
import type { Span } from "./types";

function utf8Length(codePoint: number): number {
  if (codePoint < 0x80) return 1;
  if (codePoint < 0x800) return 2;
  if (codePoint < 0x10000) return 3;
  return 4;
}

/** Maps byte offsets of one text to UTF-16 offsets (and back). */
export class OffsetMap {
  /** UTF-16 offset at each character boundary, indexed by byte offset (-1 inside a character). */
  private readonly byteToUnit: Int32Array;
  readonly byteLength: number;
  readonly text: string;

  constructor(text: string) {
    this.text = text;
    let bytes = 0;
    for (const char of text) bytes += utf8Length(char.codePointAt(0) ?? 0);
    this.byteLength = bytes;
    this.byteToUnit = new Int32Array(bytes + 1).fill(-1);
    let byte = 0;
    let unit = 0;
    for (const char of text) {
      this.byteToUnit[byte] = unit;
      byte += utf8Length(char.codePointAt(0) ?? 0);
      unit += char.length;
    }
    this.byteToUnit[byte] = unit;
  }

  /**
   * The UTF-16 offset of a byte offset. An offset inside a character or past the end is clamped
   * to the boundary before it, so a stale span can never split a character.
   */
  toUnit(byte: number): number {
    let b = Math.max(0, Math.min(Math.trunc(byte), this.byteLength));
    while (b > 0 && (this.byteToUnit[b] ?? -1) < 0) b -= 1;
    return this.byteToUnit[b] ?? 0;
  }

  /** A byte span as a UTF-16 range, `from <= to`. */
  range(span: Span): { from: number; to: number } {
    const from = this.toUnit(span.start);
    return { from, to: Math.max(from, this.toUnit(span.end)) };
  }

  /** The UTF-8 byte offset of a UTF-16 offset (for spans sent back to the core). */
  toByte(unit: number): number {
    const prefix = this.text.slice(0, Math.max(0, unit));
    let bytes = 0;
    for (const char of prefix) bytes += utf8Length(char.codePointAt(0) ?? 0);
    return bytes;
  }
}
