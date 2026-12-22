// SPDX-License-Identifier: AGPL-3.0-or-later
// How stats are shown (R-3.6.128 to R-3.6.130; insights §Q5 (a): our own SVG, no charting
// library): numbers as tiles, a day-by-day bar chart with its table as the text alternative
// (WCAG 1.1.1), and a table per actor. One set of parts for the Insights page and `stats` blocks.
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { ActorStats, DayCounts, Stats, VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { actorText } from "../changes/describe";
import { useSyncNames } from "../syncPeople";
import { formatPlainDay, formatShortDay } from "../format";
import { useLoad } from "../useLoad";

/** One count per day, every day of a window. */
export interface Day {
  readonly day: string;
  readonly count: number;
}

/** Every day from `from` to `to`, both included (`YYYY-MM-DD`). */
export function everyDay(from: string, to: string): string[] {
  const out: string[] = [];
  const [fy = 1970, fm = 1, fd = 1] = from.split("-").map(Number);
  const at = new Date(Date.UTC(fy, fm - 1, fd));
  for (let i = 0; i < 3_700; i += 1) {
    const day = at.toISOString().slice(0, 10);
    if (day > to) break;
    out.push(day);
    at.setUTCDate(at.getUTCDate() + 1);
  }
  return out;
}

export function StatTiles({ tiles }: { readonly tiles: readonly { readonly label: string; readonly value: number }[] }) {
  const intl = useIntl();
  return (
    <dl className="stat-tiles">
      {tiles.map((tile) => (
        <div key={tile.label} className="stat-tile">
          <dt className="stat-tile__label">{tile.label}</dt>
          <dd className="stat-tile__value">{intl.formatNumber(tile.value)}</dd>
        </div>
      ))}
    </dl>
  );
}

/** The chart's height in its own units; each day is 10 wide. */
const CHART_HEIGHT = 100;

/** Counts per day as bars, with the same numbers as a table under "Show as table". */
export function BarChart({ days, title, column, dayColumn }: { readonly days: readonly Day[]; readonly title: string; readonly column: string; readonly dayColumn?: string }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const max = days.reduce((m, d) => Math.max(m, d.count), 0);
  const total = days.reduce((s, d) => s + d.count, 0);
  const dayText = (day: string) => formatShortDay(intl, day, dateFormat);
  const first = days[0];
  const last = days[days.length - 1];
  const summary =
    first === undefined || last === undefined
      ? title
      : t("chart.summary", { title, total, from: dayText(first.day), to: dayText(last.day), max });
  return (
    <figure className="bar-chart">
      <figcaption className="bar-chart__title">{title}</figcaption>
      <div className="bar-chart__body">
        <span className="bar-chart__max" aria-hidden="true">
          {intl.formatNumber(max)}
        </span>
        <svg className="bar-chart__bars" role="img" aria-label={summary} viewBox={`0 0 ${String(Math.max(days.length, 1) * 10)} ${String(CHART_HEIGHT)}`} preserveAspectRatio="none">
          {days.map((d, i) => {
            const height = max === 0 ? 0 : (d.count / max) * CHART_HEIGHT;
            return (
              <rect key={d.day} className="bar-chart__bar" x={i * 10 + 1} y={CHART_HEIGHT - height} width={8} height={height}>
                <title>{t("chart.bar", { day: dayText(d.day), count: d.count })}</title>
              </rect>
            );
          })}
        </svg>
      </div>
      {first !== undefined && last !== undefined && (
        <div className="bar-chart__axis" aria-hidden="true">
          <span>{dayText(first.day)}</span>
          <span>{dayText(last.day)}</span>
        </div>
      )}
      <details className="bar-chart__table">
        <summary>{t("chart.asTable")}</summary>
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th scope="col">{dayColumn ?? t("chart.day")}</th>
                <th scope="col">{column}</th>
              </tr>
            </thead>
            <tbody>
              {days.map((d) => (
                <tr key={d.day}>
                  <th scope="row">{formatPlainDay(intl, d.day, dateFormat)}</th>
                  <td>{intl.formatNumber(d.count)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </figure>
  );
}

/** The actor stats' columns, in order (history `DayCounts`, R-3.2.39). */
export const ACTOR_COLUMNS: readonly (readonly [keyof DayCounts, MessageKey])[] = [
  ["changes", "stats.changes"],
  ["created", "stats.created"],
  ["completed", "stats.completed"],
  ["reopened", "stats.reopened"],
  ["cancelled", "stats.cancelledTasks"],
  ["removed", "stats.removed"],
  ["claimed", "stats.claimed"],
  ["released", "stats.released"],
  ["outcomes", "stats.outcomes"],
  ["undone_by_others", "stats.undoneByOthers"],
];

/**
 * An actor's name as the people list gives it (R-3.10.45: a person's display name, an agent's
 * label), else as the Changes feed words it.
 */
export function useActorName(vault: VaultId, revision: number): (actor: string) => string {
  const t = useT();
  const core = useCore();
  const people = useLoad(() => core.people({ kind: "vault", vault }), [core, vault, revision]);
  // A person and a device as the vault's server names them (app-sync §3.7).
  const sync = useSyncNames();
  const names = new Map<string, string>();
  if (people.status === "ready") for (const p of people.value) if (p.name !== null && p.name !== "") names.set(p.handle, p.name);
  return (actor) => {
    const handle = actor.startsWith("user:") ? actor.slice("user:".length) : actor;
    const named = sync.nameOf(vault, actor);
    // Only a person's server name is a member handle; a device's is free text, never a person's.
    const viaHandle = actor.startsWith("user:") && named !== undefined ? names.get(named) : undefined;
    return names.get(handle) ?? viaHandle ?? actorText(t, actor, named);
  };
}

/** Each actor's totals over the window, one row each, in actor order (R-3.2.39). */
export function ActorTable({ vault, actors, revision }: { readonly vault: VaultId; readonly actors: readonly ActorStats[]; readonly revision: number }) {
  const t = useT();
  const intl = useIntl();
  const nameOf = useActorName(vault, revision);
  return (
    <div className="table-scroll">
      <table className="stats-table">
        <thead>
          <tr>
            <th scope="col">{t("stats.actor")}</th>
            {ACTOR_COLUMNS.map(([key, label]) => (
              <th key={key} scope="col">
                {t(label)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {actors.map((a) => (
            <tr key={a.actor}>
              <th scope="row">{nameOf(a.actor)}</th>
              {ACTOR_COLUMNS.map(([key]) => (
                <td key={key}>{intl.formatNumber(a.totals[key])}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** The changes per day of `actors` (all of them, or the one named) over the window, every day listed. */
export function changesPerDay(stats: Extract<Stats, { kind: "actors" }>, actor: string | null): Day[] {
  const counts = new Map<string, number>();
  for (const a of stats.actors) {
    if (actor !== null && a.actor !== actor) continue;
    for (const d of a.days) counts.set(d.day, (counts.get(d.day) ?? 0) + d.counts.changes);
  }
  return everyDay(stats.from, stats.to).map((day) => ({ day, count: counts.get(day) ?? 0 }));
}

/** Stats as the core answered them: the counts as tiles, a chart and, for actors, their table. */
export function StatsResult({ vault, stats, revision, actor = null }: { readonly vault: VaultId; readonly stats: Stats; readonly revision: number; readonly actor?: string | null }) {
  const t = useT();
  switch (stats.kind) {
    case "notes":
      return (
        <StatTiles
          tiles={[
            { label: t("stats.notes"), value: stats.notes },
            { label: t("stats.links"), value: stats.links },
            { label: t("stats.broken"), value: stats.broken },
            { label: t("stats.orphans"), value: stats.orphans },
          ]}
        />
      );
    case "tasks": {
      const days = stats.done_per_day.length;
      const done = stats.done_per_day.reduce((s, d) => s + d.count, 0);
      return (
        <>
          <StatTiles
            tiles={[
              { label: t("stats.open"), value: stats.totals.open },
              { label: t("stats.overdue"), value: stats.totals.overdue },
              { label: t("stats.doneWindow", { days }), value: done },
              { label: t("stats.doneAll"), value: stats.totals.done },
              { label: t("stats.cancelledAll"), value: stats.totals.cancelled },
            ]}
          />
          <BarChart days={stats.done_per_day} title={t("stats.donePerDay")} column={t("stats.completed")} />
        </>
      );
    }
    case "agents":
      // The agents' track record has its own parts (Scorecards.tsx, R-3.6.133); no `stats` block asks for it.
      return null;
    case "actors":
      return stats.actors.length === 0 ? (
        <p className="section__status">{t("stats.noActors")}</p>
      ) : (
        <>
          <ActorTable vault={vault} revision={revision} actors={actor === null ? stats.actors : stats.actors.filter((a) => a.actor === actor)} />
          <BarChart days={changesPerDay(stats, actor)} title={t("stats.changesPerDay")} column={t("stats.changes")} />
          <p className="section__status">{t("stats.utcDays")}</p>
        </>
      );
  }
}
