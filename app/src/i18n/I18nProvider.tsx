// SPDX-License-Identifier: AGPL-3.0-or-later
import { createContext, use, useEffect, useMemo, useState, useSyncExternalStore, type ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { readDeviceSetting, writeDeviceSetting } from "../platform/deviceSettings";
import { DATE_FORMAT_STORAGE_KEY, parseDateFormat, type DateFormat } from "./dateFormat";
import { LANGUAGE_STORAGE_KEY, parseLanguagePreference, resolveLanguage, SOURCE_LOCALE, type LanguagePreference, type Locale } from "./locales";
import { loadMessages, SOURCE_MESSAGES, type Messages } from "./messages";

interface Loaded {
  readonly locale: Locale;
  readonly messages: Messages;
}

interface LanguageState {
  /** The language setting: "system" or a picked locale (R-3.6.5). */
  readonly preference: LanguagePreference;
  readonly setPreference: (preference: LanguagePreference) => void;
}

const LanguageContext = createContext<LanguageState | null>(null);

export interface DateFormatState {
  /** The date format setting: follow the language, or a fixed one (R-3.6.7, R-3.6.25). */
  readonly preference: DateFormat;
  readonly setPreference: (preference: DateFormat) => void;
}

// Outside the provider (a component rendered on its own in a test) dates follow the language.
const DateFormatContext = createContext<DateFormatState>({
  preference: "language",
  setPreference: () => undefined,
});

// The system's languages, followed while the app runs (the browser fires `languagechange`).
function subscribeSystem(onChange: () => void): () => void {
  window.addEventListener("languagechange", onChange);
  return () => {
    window.removeEventListener("languagechange", onChange);
  };
}
// A string, so the snapshot is stable between changes.
const systemSnapshot = () => navigator.languages.join("\n");

/**
 * Provides the messages for the language setting: a picked locale, or the system's languages
 * (`languages` overrides them, for tests). The source catalogue renders at once; another locale's
 * catalogue is swapped in when it has loaded, so a change applies without a restart.
 */
export function I18nProvider({
  languages,
  children,
}: {
  readonly languages?: readonly string[];
  readonly children: ReactNode;
}) {
  const live = useSyncExternalStore(subscribeSystem, systemSnapshot);
  const system = useMemo(() => languages ?? live.split("\n").filter((tag) => tag !== ""), [languages, live]);
  const [preference, setPreferenceState] = useState<LanguagePreference>(() => parseLanguagePreference(readDeviceSetting(LANGUAGE_STORAGE_KEY)));
  const [dateFormat, setDateFormat] = useState<DateFormat>(() => parseDateFormat(readDeviceSetting(DATE_FORMAT_STORAGE_KEY)));
  const wanted = resolveLanguage(preference, system);
  const [loaded, setLoaded] = useState<Loaded>({ locale: SOURCE_LOCALE, messages: SOURCE_MESSAGES });

  useEffect(() => {
    let current = true;
    void loadMessages(wanted).then((messages) => {
      if (current) setLoaded({ locale: wanted, messages });
    });
    return () => {
      current = false;
    };
  }, [wanted]);

  useEffect(() => {
    document.documentElement.lang = loaded.locale;
  }, [loaded.locale]);

  const language = useMemo<LanguageState>(
    () => ({
      preference,
      setPreference: (next) => {
        writeDeviceSetting(LANGUAGE_STORAGE_KEY, next);
        setPreferenceState(next);
      },
    }),
    [preference],
  );

  const dates = useMemo<DateFormatState>(
    () => ({
      preference: dateFormat,
      setPreference: (next) => {
        writeDeviceSetting(DATE_FORMAT_STORAGE_KEY, next);
        setDateFormat(next);
      },
    }),
    [dateFormat],
  );

  return (
    <LanguageContext value={language}>
      <DateFormatContext value={dates}>
        <IntlProvider locale={loaded.locale} defaultLocale={SOURCE_LOCALE} messages={loaded.messages}>
          {children}
        </IntlProvider>
      </DateFormatContext>
    </LanguageContext>
  );
}

/** The language setting and its setter (Settings, R-3.6.25). */
export function useLanguage(): LanguageState {
  const state = use(LanguageContext);
  if (state === null) throw new Error("useLanguage outside I18nProvider");
  return state;
}

/**
 * Hands the date format setting into a tree rendered in its own React root (an editor widget), so
 * its dates follow the setting as the app's do (R-3.6.7).
 */
export function DateFormatBridge({ state, children }: { readonly state: DateFormatState; readonly children: ReactNode }) {
  return <DateFormatContext value={state}>{children}</DateFormatContext>;
}

/** The date format setting and its setter (Settings, R-3.6.25); "language" outside the provider. */
export function useDateFormat(): DateFormatState {
  return use(DateFormatContext);
}
