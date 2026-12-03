// SPDX-License-Identifier: AGPL-3.0-or-later
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import type { Recurrence, RuleRepeat } from "../../core/types";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import fi from "../../i18n/locales/fi.json";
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
    expect(say({ kind: "month_on", day: 1 })).toBe("every month on the 1st");
    expect(say({ kind: "month_on", day: 22 })).toBe("every month on the 22nd");
    expect(say({ kind: "year_on", month: 12, day: 24 })).toBe("every year on December 24");
    expect(say({ kind: "year_on", month: 2, day: 29 })).toBe("every year on February 29");
    expect(say({ kind: "interval", n: 2, unit: "week" }, true)).toBe("every 2 weeks, counted from completion");
  });

  it("takes day and month names from Intl and the words from the catalogue (de-DE, fi)", () => {
    const sag = wording("de-DE", de);
    expect(sag({ kind: "weekdays", days: ["mon", "fri"] })).toBe("jeden Montag und Freitag");
    expect(sag({ kind: "interval", n: 2, unit: "day" })).toBe("alle 2 Tage");
    expect(sag({ kind: "month_on", day: 15 })).toBe("jeden Monat am 15.");
    expect(wording("fi", fi)({ kind: "year_on", month: 12, day: 24 })).toBe("joka vuosi 24. joulukuuta");
  });
});
