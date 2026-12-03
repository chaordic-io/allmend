// SPDX-License-Identifier: AGPL-3.0-or-later
// A locale's message lookup and "and" list outside React, as the app's useT and useList give them.
import { createIntl } from "react-intl";
import type { MessageKey } from "../i18n/messages";

/** `t` and `list` for `locale`, from its catalogue. */
export function intlFor(locale: string, messages: Record<string, string>) {
  const intl = createIntl({ locale, messages });
  const t = (key: MessageKey, values?: Record<string, string | number>) => intl.formatMessage({ id: key }, values);
  const list = (items: readonly string[]) => intl.formatList(items, { type: "conjunction" });
  return { intl, t, list };
}
