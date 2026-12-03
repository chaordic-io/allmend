// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings, "Version history" (R-3.6.113; R-3.3.100): how long each mounted vault's history keeps
// every change, written into its config.toml by the core as one change by this app.
import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { VaultId, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { useReportError } from "../CoreErrorMessage";
import { useLoad } from "../useLoad";

/** The choices offered, in days (R-3.6.113): the default and longer, never shorter (assumed 2026-12-01, not confirmed). */
export const HISTORY_DAY_CHOICES = [30, 60, 90, 180, 365] as const;

/** The default, which the core writes as no key at all (R-3.3.100). */
const DEFAULT_DAYS = 30;

function VaultHistory({ vault, days, onChanged }: { readonly vault: VaultSummary; readonly days: number; readonly onChanged: (days: number) => void }) {
  const t = useT();
  const core = useCore();
  const fail = useReportError();
  const { bump } = useAppState();
  const labelId = useId();
  // A value the file holds that isn't offered (written by hand) is offered too, so it shows as it is.
  const choices = [...new Set<number>([...HISTORY_DAY_CHOICES, days])].sort((a, b) => a - b);
  return (
    <li className="list__row list__row--actions">
      <span id={labelId} className="list__title">
        {t("settings.historyDaysFor", { vault: vault.name })}
      </span>
      <select
        className="settings__select"
        aria-labelledby={labelId}
        value={days}
        onChange={(event) => {
          const next = Number(event.target.value);
          void core.applyOps(vault.id, [{ kind: "set_history_days", days: next === DEFAULT_DAYS ? null : next }]).then(() => {
            onChanged(next);
            bump();
          }, fail);
        }}
      >
        {choices.map((d) => (
          <option key={d} value={d}>
            {d === DEFAULT_DAYS ? t("settings.historyDaysDefault", { days: d }) : t("settings.historyDays", { days: d })}
          </option>
        ))}
      </select>
    </li>
  );
}

/** "Version history": one choice per mounted vault (R-3.6.113), following each vault's config as it changes (R-3.6.116). */
export function HistorySetting() {
  const t = useT();
  const core = useCore();
  const { vaults: mounted, revision } = useAppState();
  const headingId = useId();
  // The vaults read again whenever something changed (R-3.6.116): a `history_days` written by
  // hand, another device's sync or an undo shows without a restart.
  const fresh = useLoad(() => core.listVaults(), [core, revision]);
  const current = fresh.status === "ready" ? fresh.value : mounted;
  // What was just chosen here, until the vaults are read again (with it).
  const [chosen, setChosen] = useState<{ readonly base: unknown; readonly days: Readonly<Record<VaultId, number>> }>({ base: null, days: {} });
  const picked = chosen.base === current ? chosen.days : {};
  const vaults = mounted?.map((v) => current?.find((c) => c.id === v.id) ?? v) ?? null;
  if (vaults === null || vaults.length === 0) return null;
  return (
    <section className="settings__section" aria-labelledby={headingId}>
      <h2 id={headingId}>{t("settings.history")}</h2>
      <p className="detail__empty">{t("settings.historyHelp")}</p>
      <ul className="list">
        {vaults.map((vault) => (
          <VaultHistory
            key={vault.id}
            vault={vault}
            days={picked[vault.id] ?? vault.history_days}
            onChanged={(days) => {
              setChosen({ base: current, days: { ...picked, [vault.id]: days } });
            }}
          />
        ))}
      </ul>
    </section>
  );
}
