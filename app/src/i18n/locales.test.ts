// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import {
  CAPTURE_GRAMMAR,
  CAPTURE_GRAMMARS,
  captureGrammarFor,
  LANGUAGE_PREFERENCES,
  LOCALE_NAMES,
  LOCALES,
  parseLanguagePreference,
  resolveLanguage,
  resolveLocale,
  SOURCE_LOCALE,
} from "./locales";

describe("R-3.6.5: which locale a user gets", () => {
  it("serves each launch locale for its own tag, in any case", () => {
    for (const locale of LOCALES) {
      expect(resolveLocale([locale])).toBe(locale);
      expect(resolveLocale([locale.toLowerCase()])).toBe(locale);
    }
  });

  it("matches the region, then the language's first variant", () => {
    expect(resolveLocale(["de-CH"])).toBe("de-CH");
    expect(resolveLocale(["de-AT"])).toBe("de-DE");
    expect(resolveLocale(["de"])).toBe("de-DE");
    expect(resolveLocale(["en"])).toBe("en-US");
    expect(resolveLocale(["en-AU"])).toBe("en-US");
    expect(resolveLocale(["fr-CA"])).toBe("fr-FR");
    expect(resolveLocale(["fr-CH"])).toBe("fr-FR");
    expect(resolveLocale(["sv-FI"])).toBe("sv");
    expect(resolveLocale(["fi-FI"])).toBe("fi");
  });

  it("serves Bokmål for Norwegian and Nynorsk", () => {
    expect(resolveLocale(["no"])).toBe("nb");
    expect(resolveLocale(["nn-NO"])).toBe("nb");
    expect(resolveLocale(["nb-NO"])).toBe("nb");
  });

  it("takes the first preferred language it has, and falls back to en-US", () => {
    expect(resolveLocale(["ja-JP", "da-DK", "de-DE"])).toBe("da");
    expect(resolveLocale(["ja-JP", "zh"])).toBe(SOURCE_LOCALE);
    expect(resolveLocale([])).toBe(SOURCE_LOCALE);
    expect(resolveLocale(["not a tag", "it"])).toBe("it-IT");
  });

  it("always answers with a launch locale", () => {
    fc.assert(
      fc.property(fc.array(fc.oneof(fc.string(), fc.constantFrom(...LOCALES, "pt-BR", "de-LI", "x-foo"))), (preferred) => {
        expect(LOCALES).toContain(resolveLocale(preferred));
      }),
    );
  });
});

describe("R-3.6.5: the language setting", () => {
  it("offers System and every launch locale, each with a name of its own", () => {
    expect(LANGUAGE_PREFERENCES).toEqual(["system", ...LOCALES]);
    const names = LOCALES.map((locale) => LOCALE_NAMES[locale]);
    expect(new Set(names).size).toBe(LOCALES.length);
    expect(LOCALE_NAMES["de-CH"]).toBe("Deutsch (Schweiz)");
    expect(LOCALE_NAMES.nb).toBe("Norsk bokmål");
  });

  it("uses a picked locale whatever the system says, and resolves System from the system", () => {
    fc.assert(
      fc.property(fc.constantFrom(...LOCALES), fc.array(fc.string()), (locale, system) => {
        expect(resolveLanguage(locale, system)).toBe(locale);
        expect(resolveLanguage("system", system)).toBe(resolveLocale(system));
      }),
    );
    expect(resolveLanguage("system", ["de-AT"])).toBe("de-DE");
  });

  it("reads a stored setting, and anything unknown as System", () => {
    for (const preference of LANGUAGE_PREFERENCES) expect(parseLanguagePreference(preference)).toBe(preference);
    fc.assert(
      fc.property(fc.option(fc.string()), (stored) => {
        expect(LANGUAGE_PREFERENCES).toContain(parseLanguagePreference(stored));
      }),
    );
    expect(parseLanguagePreference(null)).toBe("system");
    expect(parseLanguagePreference("de")).toBe("system");
  });
});

describe("R-3.7.12: the capture grammar each UI locale uses", () => {
  it("maps every launch locale, and any tag, to a grammar the core ships", () => {
    expect(captureGrammarFor("en-US")).toBe("en-US");
    expect(captureGrammarFor("en-GB")).toBe("en-GB");
    for (const locale of LOCALES) expect(CAPTURE_GRAMMARS).toContain(CAPTURE_GRAMMAR[locale]);
    fc.assert(fc.property(fc.string(), (tag) => (CAPTURE_GRAMMARS as readonly string[]).includes(captureGrammarFor(tag))));
  });
});
