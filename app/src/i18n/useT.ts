// SPDX-License-Identifier: AGPL-3.0-or-later
import { useCallback, type ReactNode } from "react";
import { useIntl } from "react-intl";
import type { MessageKey } from "./messages";

type Values = Record<string, string | number | Date>;

/** A typed message lookup: `t("nav.inbox")`. Keys are checked against the source catalogue. */
export function useT(): (key: MessageKey, values?: Values) => string {
  const intl = useIntl();
  return useCallback((key, values) => intl.formatMessage({ id: key }, values), [intl]);
}

/** The locale's "and" list of names ("Sam and Mia", Intl.ListFormat through react-intl). */
export function useList(): (items: readonly string[]) => string {
  const intl = useIntl();
  return useCallback((items) => intl.formatList(items, { type: "conjunction" }), [intl]);
}

/**
 * A typed message lookup whose values may be React elements (a button inside a sentence), so a
 * sentence stays one message, word order and all, in every language. Returns what React renders.
 */
export function useRichT(): (key: MessageKey, values: Record<string, ReactNode>) => ReactNode {
  const intl = useIntl();
  return useCallback((key, values) => intl.formatMessage({ id: key }, values), [intl]);
}
