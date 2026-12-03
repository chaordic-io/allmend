// SPDX-License-Identifier: AGPL-3.0-or-later
// Light and dark themes. The preference is per device (a UI setting, not vault content): it follows
// the system unless the user picks one.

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
