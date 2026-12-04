// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { OffsetMap } from "./spans";

const utf8 = (s: string) => new TextEncoder().encode(s).length;
const text = fc.string({ unit: "grapheme", maxLength: 40 });

describe("R-3.6.19: the core's UTF-8 byte spans as UTF-16 positions", () => {
  it("maps every character boundary exactly, and back", () => {
    fc.assert(
      fc.property(text, (s) => {
        const map = new OffsetMap(s);
        expect(map.byteLength).toBe(utf8(s));
        const check = (unit: number) => {
          const byte = utf8(s.slice(0, unit));
          expect(map.toUnit(byte)).toBe(unit);
          expect(map.toByte(unit)).toBe(byte);
        };
        let unit = 0;
        for (const char of s) {
          check(unit);
          unit += char.length;
        }
        check(unit);
      }),
    );
  });

  it("never splits a character: an offset inside one, or past the end, is clamped", () => {
    fc.assert(
      fc.property(text, fc.integer({ min: -5, max: 200 }), (s, byte) => {
        const unit = new OffsetMap(s).toUnit(byte);
        expect(unit).toBeGreaterThanOrEqual(0);
        expect(unit).toBeLessThanOrEqual(s.length);
        const code = s.charCodeAt(unit);
        expect(code >= 0xdc00 && code <= 0xdfff).toBe(false);
      }),
    );
  });

  it("converts spans past multi-byte characters", () => {
    const s = "Café ☕ 🎉 [[Plan]]";
    const map = new OffsetMap(s);
    const start = utf8("Café ☕ 🎉 ");
    expect(map.range({ start, end: start + utf8("[[Plan]]") })).toEqual({ from: s.indexOf("[["), to: s.length });
    expect(map.range({ start: 10, end: 2 })).toEqual({ from: map.toUnit(10), to: map.toUnit(10) });
  });
});

// R-3.6.154: built on every parse, the map takes a fast path for ASCII and walks code units
// otherwise; it answers exactly as the character-by-character reading it replaced, lone
// surrogates included (a text pasted from anywhere can hold one).
describe("R-3.6.154: OffsetMap's fast paths answer as the reference reading", () => {
  const reference = (s: string) => {
    const length = (cp: number) => (cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4);
    let bytes = 0;
    const table = new Map<number, number>();
    let unit = 0;
    for (const char of s) {
      table.set(bytes, unit);
      bytes += length(char.codePointAt(0) ?? 0);
      unit += char.length;
    }
    table.set(bytes, unit);
    return { bytes, table };
  };
  const anyUnits = fc.string({ unit: "binary", maxLength: 60 });
  const ascii = fc.string({ unit: fc.integer({ min: 0, max: 0x7f }).map((c) => String.fromCharCode(c)), maxLength: 300 });

  it.each([
    ["any code units, lone surrogates too", anyUnits],
    ["ASCII only", ascii],
  ])("%s", (_name, strings) => {
    fc.assert(
      fc.property(strings, fc.integer({ min: -3, max: 400 }), (s, probe) => {
        const map = new OffsetMap(s);
        const { bytes, table } = reference(s);
        expect(map.byteLength).toBe(bytes);
        for (const [byte, unit] of table) {
          expect(map.toUnit(byte)).toBe(unit);
          expect(map.toByte(unit)).toBe(byte);
        }
        // Any offset lands on a boundary at or before it.
        const clamped = Math.max(0, Math.min(probe, bytes));
        let b = clamped;
        while (!table.has(b)) b -= 1;
        expect(map.toUnit(probe)).toBe(table.get(b));
      }),
    );
  });
});
