// SPDX-License-Identifier: AGPL-3.0-or-later
import type { IntlShape } from "react-intl";
import type { Token } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { formatDateValue } from "../format";
import type { DateFormat } from "../../i18n/dateFormat";

type T = (key: MessageKey, values?: Record<string, string | number>) => string;

const DATE_CHIPS: Readonly<Record<string, MessageKey>> = {
  due: "chip.due",
  start: "chip.start",
  remind: "chip.remind",
  done: "chip.done",
  cancelled: "chip.cancelled",
};

/** The chip a token shows as in the editor (06 "Notes": tokens render as chips). */
export function chipLabel(token: Token, intl: IntlShape, t: T, dateFormat: DateFormat = "language"): string {
  const value = token.value ?? "";
  const dateChip = DATE_CHIPS[token.key];
  if (dateChip !== undefined) {
    return t(dateChip, { date: formatDateValue(intl, value, dateFormat) });
  }
  switch (token.key) {
    // R-3.6.59: "Priority: High"; a value that is no level (`@p(1)` of earlier drafts) as written.
    case "p":
      return t("task.priority", { p: value });
    case "every":
      return `↻ ${value}`;
    case "assign":
      return `@${value}`;
    case "project":
      return `▸ ${value}`;
    default:
      return token.value === null ? `@${token.key}` : `${token.key}: ${value}`;
  }
}
