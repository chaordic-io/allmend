// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { MemoryStorage } from "@vault-wasm/js/src/storage";
import type { DateOrder, PlainDate } from "../core/types";
import { coreDateOrder, coreWasm } from "../test/coreParse";
import { DATE_FORMATS, dateOrderOf, formatNumericDate, parseDateFormat, parseNumericDate, typedDateOrder, type DateFormat } from "./dateFormat";
import { captureGrammarFor, LOCALES } from "./locales";

// R-3.6.7, R-3.6.25 (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md);
// with "Follow language" a typed date is read in the capture grammar's order (R-3.7.12;
// docs/decisions/2026-11-27-the-date-field-reads-typed-dates-in-the-capture-grammar-s-or.md).

const TODAY = "2026-11-27" as PlainDate;

/** The order the field reads in for a locale and setting, the grammar's from the real core. */
const orderFor = (locale: string, format: DateFormat): DateOrder | null => typedDateOrder(format, coreDateOrder(captureGrammarFor(locale)));
/** A typed date read as the field reads it in `locale` with `format`. */
const read = (text: string, locale: string, format: DateFormat) => parseNumericDate(text, orderFor(locale, format), TODAY);

describe("the date format setting", () => {
  it("writes today in each fixed format, and in the language's own digits when following it", () => {
    expect(formatNumericDate("en-US", "dmy-dot", TODAY)).toBe("27.11.2026");
    expect(formatNumericDate("en-US", "dmy-slash", TODAY)).toBe("27/11/2026");
    expect(formatNumericDate("de-DE", "mdy", TODAY)).toBe("11/27/2026");
    expect(formatNumericDate("de-CH", "ymd", TODAY)).toBe("2026-11-27");
    // Following the language is Intl's numeric date.
    expect(formatNumericDate("de-CH", "language", TODAY)).toBe("27.11.2026");
    expect(formatNumericDate("en-US", "language", TODAY)).toBe("11/27/2026");
    expect(formatNumericDate("en-GB", "language", TODAY)).toBe("27/11/2026");
    expect(formatNumericDate("sv", "language", TODAY)).toBe("2026-11-27");
    for (const locale of LOCALES) {
      expect(formatNumericDate(locale, "language", TODAY)).toBe(
        new Intl.DateTimeFormat(locale, { timeZone: "UTC", day: "2-digit", month: "2-digit", year: "numeric" }).format(new Date("2026-11-27T00:00:00Z")),
      );
    }
    expect(formatNumericDate("en-US", "ymd", "someday")).toBe("someday");
  });

  it("reads a stored setting, anything unknown as following the language", () => {
    for (const format of DATE_FORMATS) expect(parseDateFormat(format)).toBe(format);
    expect(parseDateFormat(null)).toBe("language");
    expect(parseDateFormat("dd.mm.yyyy")).toBe("language");
  });

  it("gives capture the fixed format's order, or null to follow the grammar", () => {
    expect(dateOrderOf("language")).toBeNull();
    expect(dateOrderOf("dmy-dot")).toBe("dmy");
    expect(dateOrderOf("dmy-slash")).toBe("dmy");
    expect(dateOrderOf("mdy")).toBe("mdy");
    expect(dateOrderOf("ymd")).toBe("ymd");
  });
});

describe("reading a typed date", () => {
  it("reads the setting's order, with any of . / - or a space between", () => {
    expect(read("3/4/2027", "en-US", "language")).toBe("2027-03-04");
    expect(read("3/4/2027", "en-GB", "language")).toBe("2027-04-03");
    expect(read("3.4.2027", "de-CH", "language")).toBe("2027-04-03");
    expect(read("3.4.2027", "de-CH", "mdy")).toBe("2027-03-04");
    expect(read("2027 4 3", "en-US", "ymd")).toBe("2027-04-03");
    expect(read("03-04-2027", "nl-NL", "language")).toBe("2027-04-03");
  });

  it("follows the capture grammar's order with Follow language: day-first everywhere but en-US", () => {
    // Regression: sv read `3/4` year-first as Intl writes its dates (4 March), while quick
    // capture read it as 3 April ("yes on all", product owner, 2026-11-27).
    const cases: [string, string, string][] = [
      ["sv", "3/4", "2026-04-03"],
      ["sv", "3/4/2027", "2027-04-03"],
      ["sv", "2027-04-03", "2027-04-03"],
      ["de-CH", "3.4.", "2026-04-03"],
      ["de-CH", "3/4/27", "2027-04-03"],
      ["en-GB", "3/4", "2026-04-03"],
      ["en-US", "3/4", "2026-03-04"],
      ["en-US", "2027-04-03", "2027-04-03"],
      ["fi", "3.4.2027", "2027-04-03"],
      ["nb", "03.04", "2026-04-03"],
    ];
    for (const [locale, text, date] of cases) expect(read(text, locale, "language"), `${locale} ${text}`).toBe(date);
    expect(orderFor("sv", "language")).toBe("dmy");
    expect(orderFor("en-US", "language")).toBe("mdy");
    // A fixed format still decides.
    expect(read("3/4", "sv", "mdy")).toBe("2026-03-04");
    expect(read("3/4", "en-US", "dmy-slash")).toBe("2026-04-03");
  });

  it("reads only ISO while the grammar's order is not known", () => {
    expect(typedDateOrder("language", null)).toBeNull();
    expect(typedDateOrder("ymd", null)).toBe("ymd");
    expect(parseNumericDate("2027-04-03", null, TODAY)).toBe("2027-04-03");
    expect(parseNumericDate("3/4/2027", null, TODAY)).toBeNull();
  });

  it("takes a two-digit year as this century's and a missing one as this year's", () => {
    expect(read("24.12.", "de-DE", "language")).toBe("2026-12-24");
    expect(read("12/24", "en-US", "language")).toBe("2026-12-24");
    expect(read("24/12/27", "fr-FR", "language")).toBe("2027-12-24");
  });

  it("reads ISO whatever the setting", () => {
    for (const format of DATE_FORMATS) expect(read("2027-03-04", "en-US", format)).toBe("2027-03-04");
  });

  it("refuses what isn't a real date", () => {
    for (const text of ["", "soon", "31/02/2027", "13/13/2027", "1/2/3/4", "1.2.20271", "0/1/2027", "1/1/0999", "123/1/2027", "1/1/202"])
      expect(read(text, "en-GB", "language")).toBeNull();
    expect(read("2/29/2027", "en-US", "language")).toBeNull();
    expect(read("2/29/2028", "en-US", "language")).toBe("2028-02-29");
  });

  it("reads back every date it writes, in every format and locale (property)", () => {
    const date = fc
      .date({ min: new Date("1000-01-01T00:00:00Z"), max: new Date("9999-12-31T00:00:00Z"), noInvalidDate: true })
      .map((d) => d.toISOString().slice(0, 10) as PlainDate);
    fc.assert(
      fc.property(date, fc.constantFrom(...DATE_FORMATS), fc.constantFrom(...LOCALES), (d, format, locale) => {
        expect(read(formatNumericDate(locale, format, d), locale, format)).toBe(d);
      }),
    );
  });

  it("never throws on any text (property)", () => {
    fc.assert(
      fc.property(fc.string(), fc.constantFrom<DateOrder | null>("dmy", "mdy", "ymd", null), (text, order) => {
        const parsed = parseNumericDate(text, order, TODAY);
        expect(parsed === null || /^\d{4}-\d{2}-\d{2}$/.test(parsed)).toBe(true);
      }),
    );
  });
});

describe("the date field and quick capture", () => {
  it("read a typed numeric date as the same day with Follow language, in every launch locale", async () => {
    const vault = (await coreWasm().openVault("v", new MemoryStorage(), { init: { name: "V", timezone: "UTC" } })) as {
      capturePreview(text: string, ignored: unknown, locale: string, order: string | null): { title: string; due?: string };
    };
    for (const locale of LOCALES) {
      // What quick capture reads (no date_order: the grammar's own) and what the field reads.
      const captured = (text: string) => vault.capturePreview(`Pay rent ${text}`, [], captureGrammarFor(locale), null).due;
      const typed = (text: string) => read(text, locale, "language");
      expect(captured("3/4/2027"), locale).toBe(typed("3/4/2027"));
      expect(typed("3/4/2027"), locale).toBe(locale === "en-US" ? "2027-03-04" : "2027-04-03");
      expect(captured("2027-04-03"), locale).toBe(typed("2027-04-03"));
      // Without a year capture takes the next such day and the field this year's (R-3.7.4,
      // R-3.6.14): the same day and month. Capture reads `3/4` as a fraction (R-3.7.4), so `03/04`.
      expect(captured("03/04")?.slice(5), locale).toBe(typed("03/04")?.slice(5));
      expect(typed("3/4")?.slice(5), locale).toBe(typed("03/04")?.slice(5));
      expect(captured("3/4"), locale).toBeNull();
    }
  });
});
