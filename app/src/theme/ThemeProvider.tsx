// SPDX-License-Identifier: AGPL-3.0-or-later
import { createContext, use, useEffect, useMemo, useState, useSyncExternalStore, type ReactNode } from "react";
import { readDeviceSetting, writeDeviceSetting } from "../platform/deviceSettings";
import { parsePreference, resolveTheme, THEME_STORAGE_KEY, type Theme, type ThemePreference } from "./theme";

interface ThemeState {
  readonly preference: ThemePreference;
  readonly theme: Theme;
  readonly setPreference: (preference: ThemePreference) => void;
}

const ThemeContext = createContext<ThemeState | null>(null);
const DARK_QUERY = "(prefers-color-scheme: dark)";

function subscribeSystem(onChange: () => void): () => void {
  const query = window.matchMedia(DARK_QUERY);
  query.addEventListener("change", onChange);
  return () => {
    query.removeEventListener("change", onChange);
  };
}

const systemDark = () => window.matchMedia(DARK_QUERY).matches;

export function ThemeProvider({ children }: { readonly children: ReactNode }) {
  const [preference, setPreferenceState] = useState<ThemePreference>(() => parsePreference(readDeviceSetting(THEME_STORAGE_KEY)));
  const dark = useSyncExternalStore(subscribeSystem, systemDark);
  const theme = resolveTheme(preference, dark);

  useEffect(() => {
    document.documentElement.dataset["theme"] = theme;
  }, [theme]);

  const value = useMemo<ThemeState>(
    () => ({
      preference,
      theme,
      setPreference: (next) => {
        writeDeviceSetting(THEME_STORAGE_KEY, next);
        setPreferenceState(next);
      },
    }),
    [preference, theme],
  );
  return <ThemeContext value={value}>{children}</ThemeContext>;
}

export function useTheme(): ThemeState {
  const state = use(ThemeContext);
  if (state === null) throw new Error("useTheme outside ThemeProvider");
  return state;
}
