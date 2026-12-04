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

/**
 * Maps byte offsets of one text to UTF-16 offsets (and back). Built for every parse the editor
 * gets (R-3.6.49: on every edit), so it is cheap (R-3.6.154): an all-ASCII text, where a byte is
 * a code unit, needs no table at all; any other is walked once by code unit, not by the string's
 * iterator.
 */
export class OffsetMap {
  /** UTF-16 offset at each character boundary, indexed by byte offset (-1 inside a character); null: all ASCII, the identity. */
  private readonly byteToUnit: Int32Array | null;
  readonly byteLength: number;
  readonly text: string;

  constructor(text: string) {
    this.text = text;
    if (!NOT_ASCII.test(text)) {
      this.byteToUnit = null;
      this.byteLength = text.length;
      return;
    }
    const length = text.length;
    let bytes = 0;
    for (let i = 0; i < length; ) {
      const code = text.charCodeAt(i);
      const next = i + 1 < length ? text.charCodeAt(i + 1) : 0;
      // A surrogate pair is one code point of 4 bytes; a lone surrogate counts as its own 3.
      if (code >= 0xd800 && code <= 0xdbff && next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        i += 2;
      } else {
        bytes += utf8Length(code);
        i += 1;
      }
    }
    this.byteLength = bytes;
    const table = new Int32Array(bytes + 1).fill(-1);
    let byte = 0;
    for (let unit = 0; unit < length; ) {
      table[byte] = unit;
      const code = text.charCodeAt(unit);
      const next = unit + 1 < length ? text.charCodeAt(unit + 1) : 0;
      if (code >= 0xd800 && code <= 0xdbff && next >= 0xdc00 && next <= 0xdfff) {
        byte += 4;
        unit += 2;
      } else {
        byte += utf8Length(code);
        unit += 1;
      }
    }
    table[byte] = length;
    this.byteToUnit = table;
  }

  /**
   * The UTF-16 offset of a byte offset. An offset inside a character or past the end is clamped
   * to the boundary before it, so a stale span can never split a character.
   */
  toUnit(byte: number): number {
    let b = Math.max(0, Math.min(Math.trunc(byte), this.byteLength));
    if (this.byteToUnit === null) return b;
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
    if (this.byteToUnit === null) return Math.max(0, Math.min(Math.trunc(unit), this.byteLength));
    const prefix = this.text.slice(0, Math.max(0, unit));
    let bytes = 0;
    for (const char of prefix) bytes += utf8Length(char.codePointAt(0) ?? 0);
    return bytes;
  }
}

/** A character beyond ASCII: a text without one has each character one byte and one code unit. */
const NOT_ASCII = /[\u0080-\uffff]/;
