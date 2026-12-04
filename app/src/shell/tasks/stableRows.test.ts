// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.154: a reload's unchanged rows keep the objects shown before (./stableRows.ts).
import { renderHook } from "@testing-library/react";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { task } from "../../test/fakeCore";
import { keepSame, keepSameRows, keepSameTree, sameData, useKept } from "./stableRows";
import { taskTree } from "./tree";

const a = task("A");
const b = task("B", { line: 4 });
const c = task("C", { line: 5 });

describe("R-3.6.154: keepSameRows", () => {
  it("keeps the earlier object of every unchanged row, the new one of a changed row", () => {
    const again = [{ ...a }, { ...b, status: "done" as const }, { ...c }];
    const kept = keepSameRows([a, b, c], again);
    expect(kept[0]).toBe(a);
    expect(kept[1]).toBe(again[1]);
    expect(kept[2]).toBe(c);
  });

  it("is the earlier list itself when nothing changed, and follows a new order", () => {
    const before = [a, b, c];
    expect(keepSameRows(before, [{ ...a }, { ...b }, { ...c }])).toBe(before);
    const moved = keepSameRows(before, [{ ...c }, { ...a }, { ...b }]);
    expect(moved).not.toBe(before);
    expect(moved).toEqual([c, a, b]);
    expect(moved[0]).toBe(c);
  });

  it("takes the new rows when there were none, and a row whose key is new", () => {
    const next = [{ ...a }];
    expect(keepSameRows(null, next)).toBe(next);
    const d = task("D", { line: 9 });
    expect(keepSameRows([a], [a, d])[1]).toBe(d);
  });
});

describe("R-3.6.154: keepSameTree", () => {
  it("keeps the tree rows whose row and place are unchanged", () => {
    const before = taskTree([a, b, c]);
    const rows = keepSameRows([a, b, c], [{ ...a }, { ...b, title: "B2" }, { ...c }]);
    const after = keepSameTree(before, taskTree(rows));
    expect(after[0]).toBe(before[0]);
    expect(after[1]).not.toBe(before[1]);
    expect(after[2]).toBe(before[2]);
    expect(keepSameTree(before, taskTree([a, b, c]))).toBe(before);
  });
});

describe("R-3.6.154: keepSame", () => {
  const item = fc.record({ key: fc.constantFrom("a", "b", "c", "d"), value: fc.nat(3) });
  const keyOf = (x: { readonly key: string }) => x.key;
  const equal = (x: { readonly value: number }, y: { readonly value: number }) => x.value === y.value;

  it("always equals `next`, each item the earlier object where key and value match, else the new one", () => {
    fc.assert(
      fc.property(fc.uniqueArray(item, { selector: keyOf }), fc.uniqueArray(item, { selector: keyOf }), (previous, next) => {
        const kept = keepSame(previous, next, keyOf, equal);
        expect(kept).toEqual(next);
        kept.forEach((k, i) => {
          const old = previous.find((p) => p.key === k.key);
          expect(k).toBe(old !== undefined && old.value === next[i]?.value ? old : next[i]);
        });
      }),
    );
  });

  it("is `previous` itself exactly when the same items come in the same order", () => {
    fc.assert(
      fc.property(fc.uniqueArray(item, { selector: keyOf }), (previous) => {
        expect(keepSame(previous, previous.map((p) => ({ ...p })), keyOf, equal)).toBe(previous);
        if (previous.length > 1) expect(keepSame(previous, [...previous].reverse(), keyOf, equal)).not.toBe(previous);
      }),
    );
  });
});

describe("R-3.6.154: useKept", () => {
  it("merges a new input with what was shown, and gives the same for the same input", () => {
    const merge = (shown: readonly number[], input: readonly number[]) => (shown.join() === input.join() ? shown : input);
    const first = [1, 2];
    const { result, rerender } = renderHook(({ input }) => useKept(input, merge), { initialProps: { input: first } });
    expect(result.current).toBe(first);
    rerender({ input: [1, 2] });
    expect(result.current).toBe(first);
    const other = [3];
    rerender({ input: other });
    expect(result.current).toBe(other);
    rerender({ input: other });
    expect(result.current).toBe(other);
  });
});

describe("R-3.6.154: sameData", () => {
  // Keys in one order: JSON's text then says the same exactly when the data is the same.
  const sorted = (v: unknown): unknown =>
    Array.isArray(v) ? v.map(sorted) : typeof v === "object" && v !== null ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sorted((v as Record<string, unknown>)[k])])) : v;
  it("says two values from the core are the same exactly when their JSON is", () => {
    fc.assert(
      fc.property(fc.jsonValue(), fc.jsonValue(), (a, b) => {
        expect(sameData(a, b)).toBe(JSON.stringify(sorted(a)) === JSON.stringify(sorted(b)));
        expect(sameData(a, structuredClone(a))).toBe(true);
      }),
    );
  });

  it("tells an array from an object with the same entries, and a missing key from an undefined one", () => {
    expect(sameData([1], { 0: 1 })).toBe(false);
    expect(sameData({ a: undefined }, { b: undefined })).toBe(false);
  });
});
