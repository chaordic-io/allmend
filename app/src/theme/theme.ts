// SPDX-License-Identifier: AGPL-3.0-or-later
// Light and dark themes, and the colour schemes. Both are per device (UI settings, not vault
// content): the theme follows the system unless the user picks one.

export const THEME_PREFERENCES = ["system", "light", "dark"] as const;
export type ThemePreference = (typeof THEME_PREFERENCES)[number];
export type Theme = "light" | "dark";

export const THEME_STORAGE_KEY = "theme";

export function resolveTheme(preference: ThemePreference, systemDark: boolean): Theme {
  if (preference === "system") return systemDark ? "dark" : "light";
  return preference;
}

export function parsePreference(stored: string | null): ThemePreference {
  return (THEME_PREFERENCES as readonly (string | null)[]).includes(stored) ? (stored as ThemePreference) : "system";
}

/** The colour schemes (R-3.6.155): token sets in styles.css, chosen by data-scheme; each has a light and a dark version. Settings lists them in this order. */
export const SCHEMES = ["meadow", "lake", "slate", "heather", "clay", "contrast"] as const;
export type Scheme = (typeof SCHEMES)[number];

/** The scheme of a device that has picked none: Lake, the product owner's pick (2026-12-04; decision 2026-12-04-lake-is-the-default-colour-scheme; R-3.6.155). The one place the default is set. */
export const DEFAULT_SCHEME: Scheme = "lake";

export const SCHEME_STORAGE_KEY = "scheme";

/** A stored scheme, or the default for none or anything unknown. */
export function parseScheme(stored: string | null): Scheme {
  return (SCHEMES as readonly (string | null)[]).includes(stored) ? (stored as Scheme) : DEFAULT_SCHEME;
}
