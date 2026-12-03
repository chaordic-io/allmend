// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { parsePreference, resolveTheme, THEME_PREFERENCES } from "./theme";

describe("R-3.6.8: theme", () => {
  it("follows the system unless light or dark is picked", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    fc.assert(
      fc.property(fc.boolean(), (dark) => {
        expect(resolveTheme("light", dark)).toBe("light");
        expect(resolveTheme("dark", dark)).toBe("dark");
      }),
    );
  });

  it("reads a stored preference, and anything unknown as system", () => {
    for (const preference of THEME_PREFERENCES) expect(parsePreference(preference)).toBe(preference);
    fc.assert(
      fc.property(fc.option(fc.string()), (stored) => {
        expect(THEME_PREFERENCES).toContain(parsePreference(stored));
      }),
    );
    expect(parsePreference(null)).toBe("system");
    expect(parsePreference("purple")).toBe("system");
  });
});
