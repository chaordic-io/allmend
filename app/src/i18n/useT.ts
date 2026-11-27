import { useCallback } from "react";
import { useIntl } from "react-intl";
import type { MessageKey } from "./messages";

type Values = Record<string, string | number | Date>;

/** A typed message lookup: `t("nav.inbox")`. Keys are checked against the source catalogue. */
export function useT(): (key: MessageKey, values?: Values) => string {
  const intl = useIntl();
  return useCallback((key, values) => intl.formatMessage({ id: key }, values), [intl]);
}
