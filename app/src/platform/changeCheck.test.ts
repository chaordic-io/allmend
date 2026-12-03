// SPDX-License-Identifier: AGPL-3.0-or-later
// "Check for changes by other programs" (SPEC R-3.6.87): the stored setting read back. Every offered
// interval round-trips; anything else (another number, a spelling of one, nothing) is the default.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { CHANGE_CHECK_CHOICES, DEFAULT_CHANGE_CHECK } from "./agents";
import { parseChangeCheck } from "./changeCheck";

const offered = new Set<string>(CHANGE_CHECK_CHOICES.map(String));

describe("parseChangeCheck", () => {
  it("reads back every interval offered, as it is stored", () => {
    fc.assert(
      fc.property(fc.constantFrom(...CHANGE_CHECK_CHOICES), (choice) => parseChangeCheck(String(choice)) === choice),
    );
  });

  it("reads anything else, and nothing stored, as the default", () => {
    const spellings = fc.constantFrom(...CHANGE_CHECK_CHOICES.map(String)).chain((c) => fc.constantFrom(`0${c}`, `${c}.0`, ` ${c}`, `${c} `, `+${c}`, `${c}e0`, `-${c}`));
    const other = fc.oneof(fc.string(), fc.integer().map(String), spellings).filter((s) => !offered.has(s));
    fc.assert(fc.property(other, (raw) => parseChangeCheck(raw) === DEFAULT_CHANGE_CHECK));
    expect(parseChangeCheck(null)).toBe(DEFAULT_CHANGE_CHECK);
  });
});
