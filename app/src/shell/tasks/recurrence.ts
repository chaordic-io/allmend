// SPDX-License-Identifier: AGPL-3.0-or-later
// A recurring task's rule in the user's words (R-3.6.13: "↻ every Monday"). The core gives the
// rule as data (TaskRow.recurrence); the words are the catalogue's and the day and month names
// Intl's, so no rule text is parsed here and no locale is special-cased (E4).
import type { IntlShape } from "react-intl";
import type { Recurrence, RuleWeekday } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";

type T = (key: MessageKey, values?: Record<string, string | number | Date>) => string;

const WEEK: readonly RuleWeekday[] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/** A weekday's name in the locale (Intl): 2024-01-01 was a Monday. */
export function weekdayName(intl: IntlShape, day: RuleWeekday): string {
  return intl.formatDate(new Date(Date.UTC(2024, 0, 1 + WEEK.indexOf(day))), { weekday: "long", timeZone: "UTC" });
}

/** The rule in words: "every Monday and Friday", "every 2 weeks, counted from completion". */
export function describeRule(t: T, intl: IntlShape, recurrence: Recurrence): string {
  const repeat = recurrence.repeat;
  let rule: string;
  switch (repeat.kind) {
    case "day":
      rule = t("rule.day");
      break;
    case "weekday":
      rule = t("rule.weekday");
      break;
    case "weekdays":
      rule = t("rule.weekdays", { days: intl.formatList(repeat.days.map((d) => weekdayName(intl, d)), { type: "conjunction" }) });
      break;
    case "interval":
      rule = t("rule.interval", { n: repeat.n, unit: repeat.unit });
      break;
    case "month_on":
      rule = t("rule.monthOn", { n: repeat.every, day: repeat.day });
      break;
    case "month_last":
      rule = t("rule.monthLast", { n: repeat.every });
      break;
    case "month_weekday":
      // The catalogue names the weekday itself: languages decline it, or agree the ordinal with it.
      rule = t("rule.monthWeekday", { n: repeat.every, nth: repeat.nth, day: repeat.day });
      break;
    case "year_on":
      // A leap year, so 29 February is a date.
      rule = t("rule.yearOn", { date: intl.formatDate(new Date(Date.UTC(2024, repeat.month - 1, repeat.day)), { day: "numeric", month: "long", timeZone: "UTC" }) });
      break;
  }
  return recurrence.from_completion ? t("rule.fromCompletion", { rule }) : rule;
}

export { WEEK as RULE_WEEK };
