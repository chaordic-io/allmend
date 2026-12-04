// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId } from "react";
import { useT } from "../../i18n/useT";
import { SCHEMES, THEME_PREFERENCES, type Scheme, type ThemePreference } from "../../theme/theme";
import { useTheme } from "../../theme/ThemeProvider";

const THEME_LABELS = { system: "theme.system", light: "theme.light", dark: "theme.dark" } as const;
const SCHEME_LABELS = {
  meadow: "scheme.meadow",
  lake: "scheme.lake",
  slate: "scheme.slate",
  heather: "scheme.heather",
  clay: "scheme.clay",
  contrast: "scheme.contrast",
} as const;

/** Settings → Appearance: the colour scheme, each shown as a swatch drawn in its own tokens in the current mode above its radio and name, and the mode (light, dark, or the system's). Both are remembered per device. */
export function AppearanceSetting() {
  const t = useT();
  const { preference, setPreference, scheme, setScheme, theme } = useTheme();
  const headingId = useId();
  const schemeId = useId();
  const modeId = useId();
  return (
    <section className="settings__section" aria-labelledby={headingId}>
      <h2 id={headingId}>{t("theme.label")}</h2>
      <h3 id={schemeId} className="settings__subheading">
        {t("scheme.label")}
      </h3>
      <div className="schemes" role="radiogroup" aria-labelledby={schemeId}>
        {SCHEMES.map((option: Scheme) => (
          <label key={option} className="schemes__option">
            <span className="schemes__swatch" data-scheme={option} data-theme={theme} aria-hidden="true">
              <span className="schemes__sidebar">
                <span className="schemes__bar" />
              </span>
              <span className="schemes__page">
                <span className="schemes__line" />
                <span className="schemes__line schemes__line--short" />
                <span className="schemes__button" />
              </span>
            </span>
            <span className="schemes__name">
              <input
                type="radio"
                name="scheme"
                value={option}
                checked={scheme === option}
                onChange={() => {
                  setScheme(option);
                }}
              />
              {t(SCHEME_LABELS[option])}
            </span>
          </label>
        ))}
      </div>
      <h3 id={modeId} className="settings__subheading">
        {t("theme.mode")}
      </h3>
      <div className="segmented" role="radiogroup" aria-labelledby={modeId}>
        {THEME_PREFERENCES.map((option: ThemePreference) => (
          <label key={option} className="segmented__option">
            <input
              type="radio"
              name="theme"
              value={option}
              checked={preference === option}
              onChange={() => {
                setPreference(option);
              }}
            />
            <span>{t(THEME_LABELS[option])}</span>
          </label>
        ))}
      </div>
    </section>
  );
}
