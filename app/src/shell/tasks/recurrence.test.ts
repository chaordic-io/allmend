// SPDX-License-Identifier: AGPL-3.0-or-later
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import type { Recurrence, RuleRepeat } from "../../core/types";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import fi from "../../i18n/locales/fi.json";
import fr from "../../i18n/locales/fr-FR.json";
import itIT from "../../i18n/locales/it-IT.json";
import sv from "../../i18n/locales/sv.json";
import type { MessageKey } from "../../i18n/messages";
import { describeRule } from "./recurrence";

function wording(locale: string, messages: Record<string, string>) {
  const intl = createIntl({ locale, messages });
  const t = (key: MessageKey, values?: Record<string, string | number | Date>) => intl.formatMessage({ id: key }, values);
  return (repeat: RuleRepeat, fromCompletion = false) => describeRule(t, intl, { rule: "", repeat, from_completion: fromCompletion, next: null } satisfies Recurrence);
}

describe("R-3.6.13: a recurring task's rule in words", () => {
  it("words every kind of rule in en-US", () => {
    const say = wording("en-US", en);
    expect(say({ kind: "day" })).toBe("every day");
    expect(say({ kind: "weekday" })).toBe("every weekday");
    expect(say({ kind: "weekdays", days: ["mon"] })).toBe("every Monday");
    expect(say({ kind: "weekdays", days: ["mon", "thu", "sun"] })).toBe("every Monday, Thursday, and Sunday");
    expect(say({ kind: "interval", n: 1, unit: "week" })).toBe("every week");
    expect(say({ kind: "interval", n: 3, unit: "month" })).toBe("every 3 months");
    expect(say({ kind: "month_on", every: 1, day: 1 })).toBe("every month on the 1st");
    expect(say({ kind: "month_on", every: 1, day: 22 })).toBe("every month on the 22nd");
    // docs/proposals/recurrence-phrases.md: every N months, the last day, an ordinal weekday.
    expect(say({ kind: "month_on", every: 2, day: 15 })).toBe("every 2 months on the 15th");
    expect(say({ kind: "month_last", every: 1 })).toBe("every month on the last day");
    expect(say({ kind: "month_last", every: 3 })).toBe("every 3 months on the last day");
    expect(say({ kind: "month_weekday", every: 1, nth: "first", day: "mon" })).toBe("every month on the first Monday");
    expect(say({ kind: "month_weekday", every: 3, nth: "last", day: "fri" })).toBe("every 3 months on the last Friday");
    expect(say({ kind: "month_weekday", every: 1, nth: "fourth", day: "sun" })).toBe("every month on the fourth Sunday");
    expect(say({ kind: "year_on", month: 12, day: 24 })).toBe("every year on December 24");
    expect(say({ kind: "year_on", month: 2, day: 29 })).toBe("every year on February 29");
    expect(say({ kind: "interval", n: 2, unit: "week" }, true)).toBe("every 2 weeks, counted from completion");
  });

  it("takes day and month names from Intl and the words from the catalogue (de-DE, fi)", () => {
    const sag = wording("de-DE", de);
    expect(sag({ kind: "weekdays", days: ["mon", "fri"] })).toBe("jeden Montag und Freitag");
    expect(sag({ kind: "interval", n: 2, unit: "day" })).toBe("alle 2 Tage");
    expect(sag({ kind: "month_on", every: 1, day: 15 })).toBe("jeden Monat am 15.");
    expect(sag({ kind: "month_on", every: 3, day: 15 })).toBe("alle 3 Monate am 15.");
    expect(sag({ kind: "month_last", every: 3 })).toBe("alle 3 Monate am letzten Tag");
    expect(sag({ kind: "month_weekday", every: 1, nth: "second", day: "tue" })).toBe("jeden Monat am zweiten Dienstag");
    expect(wording("fi", fi)({ kind: "year_on", month: 12, day: 24 })).toBe("joka vuosi 24. joulukuuta");
    expect(wording("fi", fi)({ kind: "month_last", every: 1 })).toBe("joka kuukauden viimeinen päivä");
  });

  it("agrees the ordinal with the weekday and declines it where the language does (it-IT, sv, fr-FR)", () => {
    const dì = wording("it-IT", itIT);
    expect(dì({ kind: "month_weekday", every: 1, nth: "first", day: "mon" })).toBe("il primo lunedì di ogni mese");
    expect(dì({ kind: "month_weekday", every: 1, nth: "last", day: "sun" })).toBe("l’ultima domenica di ogni mese");
    expect(dì({ kind: "month_weekday", every: 3, nth: "first", day: "sun" })).toBe("ogni 3 mesi, la prima domenica");
    expect(wording("sv", sv)({ kind: "month_weekday", every: 1, nth: "first", day: "mon" })).toBe("första måndagen i varje månad");
    expect(wording("sv", sv)({ kind: "month_last", every: 3 })).toBe("sista dagen var 3:e månad");
    expect(wording("fr-FR", fr)({ kind: "month_weekday", every: 1, nth: "last", day: "fri" })).toBe("le dernier vendredi de chaque mois");
  });
});
