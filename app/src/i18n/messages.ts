// SPDX-License-Identifier: AGPL-3.0-or-later
import source from "./locales/en-US.json";
import { SOURCE_LOCALE, type Locale } from "./locales";

/** The source catalogue's keys: every message the UI may show. */
export type MessageKey = keyof typeof source;
export type Messages = Readonly<Record<MessageKey, string>>;

export const SOURCE_MESSAGES: Messages = source;

// One chunk per locale, loaded when needed, so the first load stays small. The source catalogue is
// in the main bundle already.
const catalogues = import.meta.glob<{ default: Messages }>(["./locales/*.json", "!./locales/en-US.json"]);

export async function loadMessages(locale: Locale): Promise<Messages> {
  if (locale === SOURCE_LOCALE) return SOURCE_MESSAGES;
  const load = catalogues[`./locales/${locale}.json`];
  if (load === undefined) throw new Error(`no catalogue for ${locale}`);
  return (await load()).default;
}
