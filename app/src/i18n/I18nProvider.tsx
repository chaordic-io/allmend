import { createContext, use, useEffect, useMemo, useState, useSyncExternalStore, type ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { readDeviceSetting, writeDeviceSetting } from "../platform/deviceSettings";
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

  return (
    <LanguageContext value={language}>
      <IntlProvider locale={loaded.locale} defaultLocale={SOURCE_LOCALE} messages={loaded.messages}>
        {children}
      </IntlProvider>
    </LanguageContext>
  );
}

/** The language setting and its setter (Settings, R-3.6.25). */
export function useLanguage(): LanguageState {
  const state = use(LanguageContext);
  if (state === null) throw new Error("useLanguage outside I18nProvider");
  return state;
}
