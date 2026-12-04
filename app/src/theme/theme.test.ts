// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { DEFAULT_SCHEME, parsePreference, parseScheme, resolveTheme, SCHEMES, THEME_PREFERENCES } from "./theme";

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

describe("R-3.6.155: scheme", () => {
  it("reads a stored scheme, and anything unknown as the default", () => {
    for (const scheme of SCHEMES) expect(parseScheme(scheme)).toBe(scheme);
    fc.assert(
      fc.property(fc.option(fc.string()), (stored) => {
        const parsed = parseScheme(stored);
        expect(SCHEMES).toContain(parsed);
        if (!(SCHEMES as readonly (string | null)[]).includes(stored)) expect(parsed).toBe(DEFAULT_SCHEME);
      }),
    );
    expect(parseScheme(null)).toBe(DEFAULT_SCHEME);
    expect(parseScheme("purple")).toBe(DEFAULT_SCHEME);
  });

  // docs/decisions/2026-12-04-lake-is-the-default-colour-scheme.md: the product owner chose Lake.
  it("defaults to Lake", () => {
    expect(DEFAULT_SCHEME).toBe("lake");
  });
});
