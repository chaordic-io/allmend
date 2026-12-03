// SPDX-License-Identifier: AGPL-3.0-or-later
// The twelve launch locales (docs/decisions/2026-11-25-twelve-launch-locales.md and
// docs/decisions/2026-11-25-locale-variants-register-and-capture-parsing.md). en-US is the source
// catalogue. Which locale a user gets is data (this list and the aliases), never a branch per
// country (CLAUDE.md "National or customer-specific rules are never hard-coded").

export const SOURCE_LOCALE = "en-US";

export const LOCALES = [
  "en-US",
  "en-GB",
  "de-DE",
  "de-CH",
  "fr-FR",
  "it-IT",
  "es-ES",
  "nl-NL",
  "sv",
  "da",
  "nb",
  "fi",
] as const;
export type Locale = (typeof LOCALES)[number];

/** Languages served by another language's catalogue: Norwegian (`no`) and Nynorsk read Bokmål. */
const LANGUAGE_ALIASES: Readonly<Record<string, string>> = { no: "nb", nn: "nb" };

function canonical(tag: string): Intl.Locale | null {
  try {
    return new Intl.Locale(tag);
  } catch {
    return null; // not a BCP 47 tag
  }
}

function matchOne(tag: string): Locale | null {
  const wanted = canonical(tag);
  if (wanted === null) return null;
  const language = LANGUAGE_ALIASES[wanted.language] ?? wanted.language;
  const candidates = LOCALES.filter((locale) => new Intl.Locale(locale).language === language);
  const sameRegion = candidates.find((locale) => new Intl.Locale(locale).region === wanted.region);
  // Same language, other region: the first listed variant (en → en-US, de-AT → de-DE).
  return sameRegion ?? candidates[0] ?? null;
}

/**
 * The locale for the user's preferred languages, in order (navigator.languages): the first one we
 * have a catalogue for, by region, then by language; otherwise the source locale.
 */
export function resolveLocale(preferred: readonly string[]): Locale {
  for (const tag of preferred) {
    const match = matchOne(tag);
    if (match !== null) return match;
  }
  return SOURCE_LOCALE;
}

/**
 * Each launch locale named in its own language, as the language setting lists them (R-3.6.5). The
 * same in every catalogue, so they are data here rather than messages.
 */
export const LOCALE_NAMES: Readonly<Record<Locale, string>> = {
  "en-US": "English (US)",
  "en-GB": "English (UK)",
  "de-DE": "Deutsch",
  "de-CH": "Deutsch (Schweiz)",
  "fr-FR": "Français",
  "it-IT": "Italiano",
  "es-ES": "Español",
  "nl-NL": "Nederlands",
  sv: "Svenska",
  da: "Dansk",
  nb: "Norsk bokmål",
  fi: "Suomi",
};

/** The language setting (R-3.6.5): follow the system's languages, or one launch locale. */
export type LanguagePreference = "system" | Locale;
export const LANGUAGE_PREFERENCES: readonly LanguagePreference[] = ["system", ...LOCALES];

/** Where the language setting is remembered on the device (like the theme, never in a vault). */
export const LANGUAGE_STORAGE_KEY = "language";

/** A stored language setting; anything unknown (or nothing) is "system". */
export function parseLanguagePreference(stored: string | null): LanguagePreference {
  return (LANGUAGE_PREFERENCES as readonly (string | null)[]).includes(stored) ? (stored as LanguagePreference) : "system";
}

/** The UI locale for a language setting: the picked locale, or the system's languages resolved. */
export function resolveLanguage(preference: LanguagePreference, systemLanguages: readonly string[]): Locale {
  return preference === "system" ? resolveLocale(systemLanguages) : preference;
}

/** The capture grammars the core ships (vault-core `Grammar::for_locale`; R-3.7.12). */
export const CAPTURE_GRAMMARS = ["en-US", "en-GB"] as const;
export type CaptureGrammar = (typeof CAPTURE_GRAMMARS)[number];

/**
 * The capture grammar each UI locale parses with (R-3.7.12: the caller chooses for a locale without
 * a grammar of its own). Parsing is English-only at launch
 * (docs/decisions/2026-11-25-locale-variants-register-and-capture-parsing.md); the other locales use
 * day-first en-GB. Data, not a branch per country.
 */
export const CAPTURE_GRAMMAR: Readonly<Record<Locale, CaptureGrammar>> = {
  "en-US": "en-US",
  "en-GB": "en-GB",
  "de-DE": "en-GB",
  "de-CH": "en-GB",
  "fr-FR": "en-GB",
  "it-IT": "en-GB",
  "es-ES": "en-GB",
  "nl-NL": "en-GB",
  sv: "en-GB",
  da: "en-GB",
  nb: "en-GB",
  fi: "en-GB",
};

/** The capture grammar for a UI locale; a tag outside the launch list resolves like the UI does. */
export function captureGrammarFor(locale: string): CaptureGrammar {
  return CAPTURE_GRAMMAR[resolveLocale([locale])];
}
