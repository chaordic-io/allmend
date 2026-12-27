// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId } from "react";
import { useIntl } from "react-intl";
import { DATE_FORMATS, formatNumericDate, parseDateFormat, type DateFormat } from "../../i18n/dateFormat";
import { useDateFormat, useLanguage } from "../../i18n/I18nProvider";
import type { MessageKey } from "../../i18n/messages";
import { localDate } from "../tasks/dates";
import { LANGUAGE_PREFERENCES, LOCALE_NAMES, parseLanguagePreference } from "../../i18n/locales";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import { useAppState } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { AboutSection } from "./AboutSection";
import { AgentsSection } from "./AgentsSection";
import { AppearanceSetting } from "./AppearanceSetting";
import { GitMergeSetting } from "./GitMergeSetting";
import { HistorySetting } from "./HistorySetting";
import { SearchSetting } from "./SearchSetting";
import { PeopleSection } from "../people/PeopleSection";
import { useAddStarterTemplates } from "../notes/templates";
import { UpdateSetting } from "../updates/Updates";
import { WebUpdateSetting } from "../updates/WebUpdates";
import { AccountsSection } from "../settings/Accounts";
import { VaultSyncRow } from "../settings/VaultSync";
import { VaultOpeners } from "../VaultOpeners";
import { OfflineNote } from "../settings/OfflineNote";
import { stateOf, useSyncStates } from "../syncStates";

/** The last part of a folder's path, `\\` or `/` separated: the name an unavailable vault is shown by. */
function folderName(folder: string): string {
  return folder.split(/[\\/]/).filter((part) => part !== "").at(-1) ?? folder;
}

/** Each date format's option, worded around today's date written in it (R-3.6.25). */
const DATE_FORMAT_LABELS: Readonly<Record<DateFormat, MessageKey>> = {
  language: "dateFormat.language",
  "dmy-dot": "dateFormat.dmy",
  "dmy-slash": "dateFormat.dmy",
  mdy: "dateFormat.mdy",
  ymd: "dateFormat.ymd",
};

/** Settings: the accounts on sync servers where the platform has them (R-3.6.169), the mounted vaults (each with "Add starter templates", R-3.6.146, and its sync, R-3.6.170), the agents (R-3.6.78), the people (R-3.6.123), the vaults' version history (R-3.6.113), the language, the date format, the theme, the sync server (phase 2), the app's updates (R-3.6.168; the web app's own, R-3.12.17), and About: the licence, the source and the third-party licences (R-3.6.145). */
export function SettingsView() {
  const t = useT();
  const platform = usePlatform();
  const { vaults, vaultError, closeVault, unavailable, retryVault, forgetVault } = useAppState();
  const addStarters = useAddStarterTemplates();
  const language = useLanguage();
  const intl = useIntl();
  const dates = useDateFormat();
  const today = localDate(new Date());
  const dateFormatId = useId();
  const vaultsId = useId();
  const languageId = useId();
  const serverId = useId();
  const sync = useSyncStates(vaults?.map((v) => v.id) ?? null);
  return (
    <div className="settings">
      <AccountsSection />
      <section className="settings__section" aria-labelledby={vaultsId}>
        <h2 id={vaultsId}>{t("settings.vaults")}</h2>
        {vaults !== null && vaults.length === 0 && unavailable.length === 0 && <p className="detail__empty">{t("vault.none.title")}</p>}
        <ul className="list">
          {(vaults ?? []).map((vault) => (
            <li key={vault.id} className="list__row list__row--actions">
              <span className="list__title">{vault.name}</span>
              <span className="list__detail">{vault.location.kind === "folder" ? vault.location.path : t("settings.inBrowser")}</span>
              {/* Nothing appears in an existing vault unasked (R-3.6.146). */}
              <button type="button" className="button" aria-label={t("template.addStartersTo", { vault: vault.name })} onClick={() => { addStarters(vault); }}>
                {t("template.addStarters")}
              </button>
              <button type="button" className="button" onClick={() => void closeVault(vault)}>
                {t("settings.closeVault")}
              </button>
              <VaultSyncRow vault={vault} status={stateOf(sync, vault.id)} />
            </li>
          ))}
          {/* Remembered but not reachable at start (R-3.6.33): retried or closed by the user. */}
          {unavailable.map((folder) => (
            <li key={folder} className="list__row list__row--actions list__row--unavailable">
              <span className="list__title">{folderName(folder)}</span>
              <span className="list__detail">{t("settings.unavailable", { path: folder })}</span>
              <button type="button" className="button" onClick={() => void retryVault(folder)}>
                {t("settings.retryVault")}
              </button>
              <button type="button" className="button" onClick={() => void forgetVault(folder)}>
                {t("settings.closeVault")}
              </button>
            </li>
          ))}
        </ul>
        {/* "Use Allmend's merge with git" for the vaults in a git repository (R-3.6.143). */}
        {vaults !== null && vaults.length > 0 && <GitMergeSetting vaults={vaults} />}
        {vaultError !== null && vaultError.code !== "unavailable" && (
          <CoreErrorMessage error={vaultError} />
        )}
        {/* The ways in, as the start page and the vault menu offer them (VaultOpeners). */}
        <VaultOpeners className="field-row" />
        <OfflineNote />
        {/* Only where no vault can be kept at all: a browser that keeps one in its storage can. */}
        {!platform.canPickFolder && !platform.browserStorage && <p className="detail__empty">{t("vault.none.unsupported")}</p>}
      </section>
      <AgentsSection />
      <SearchSetting />
      <PeopleSection />
      <HistorySetting />
      <section className="settings__section" aria-labelledby={languageId}>
        <h2 id={languageId}>{t("language.label")}</h2>
        <select
          className="settings__select"
          aria-labelledby={languageId}
          value={language.preference}
          onChange={(event) => {
            language.setPreference(parseLanguagePreference(event.target.value));
          }}
        >
          {LANGUAGE_PREFERENCES.map((option) =>
            option === "system" ? (
              <option key={option} value={option}>
                {t("language.system")}
              </option>
            ) : (
              // Each language is named in itself, so it is marked as that language for screen readers.
              <option key={option} value={option} lang={option}>
                {LOCALE_NAMES[option]}
              </option>
            ),
          )}
        </select>
      </section>
      <section className="settings__section" aria-labelledby={dateFormatId}>
        <h2 id={dateFormatId}>{t("dateFormat.label")}</h2>
        <select
          className="settings__select"
          aria-labelledby={dateFormatId}
          value={dates.preference}
          onChange={(event) => {
            dates.setPreference(parseDateFormat(event.target.value));
          }}
        >
          {DATE_FORMATS.map((option) => (
            <option key={option} value={option}>
              {t(DATE_FORMAT_LABELS[option], { example: formatNumericDate(intl.locale, option, today) })}
            </option>
          ))}
        </select>
      </section>
      <AppearanceSetting />
      {/* Where the platform has no accounts (the web until its own sign-in, app-sync step 9). */}
      {platform.accounts === undefined && (
        <section className="settings__section" aria-labelledby={serverId}>
          <h2 id={serverId}>{t("settings.server")}</h2>
          <p className="detail__empty">{t("settings.serverLater")}</p>
        </section>
      )}
      <UpdateSetting />
      {/* The web app's own: its version and build, and "Check for a new version" (R-3.12.17). */}
      <WebUpdateSetting />
      <AboutSection />
    </div>
  );
}
