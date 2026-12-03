// SPDX-License-Identifier: AGPL-3.0-or-later
// Agent scorecards (R-3.6.132, R-3.6.133; docs/proposals/agent-scorecards.md §3.5): each agent's
// track record as the core counts it (R-3.2.42 to R-3.2.45). Every number is the core's; this
// file only words them: counts always, a rate with its range under 30 cases and nothing but the
// counts under 5, no overall score, no ranking unless the person sorts.
import { useId, useState } from "react";
import { useIntl, type IntlShape } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError } from "../../core/errors";
import type { AgentScorecard, Rate, ScoreBy, Stats, VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { agentKey } from "../agents/agents";
import { useAppState } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { useLoad, type Load } from "../useLoad";
import { Choice, TagField, useProjectChoice } from "./Choice";
import { BarChart, useActorName } from "./StatsParts";

type T = ReturnType<typeof useT>;

/** The days an Agents card's track record covers (R-3.6.132). */
export const CARD_DAYS = 30;

/** A share as a percentage in the language's form. */
function percent(intl: IntlShape, x: number | null): string {
  return intl.formatNumber(x ?? 0, { style: "percent", maximumFractionDigits: 0 });
}

/** A rate's words beside its counts (R-3.2.44): "too few to say", the rate and its range, or the rate. */
export function rateText(t: T, intl: IntlShape, rate: Rate): string {
  switch (rate.show) {
    case "few":
      return t("scorecard.rate.few");
    case "range":
      return t("scorecard.rate.range", { rate: percent(intl, rate.rate), low: percent(intl, rate.low), high: percent(intl, rate.high) });
    case "rate":
      return t("scorecard.rate.plain", { rate: percent(intl, rate.rate) });
  }
}

/** Minutes as a duration in the language's units: minutes under an hour, hours under a day, else days. */
export function durationText(intl: IntlShape, minutes: number): string {
  const unit = (value: number, name: "minute" | "hour" | "day") => intl.formatNumber(value, { style: "unit", unit: name, unitDisplay: "short", maximumFractionDigits: value < 10 && name !== "minute" ? 1 : 0 });
  if (minutes < 60) return unit(minutes, "minute");
  if (minutes < 24 * 60) return unit(minutes / 60, "hour");
  return unit(minutes / (24 * 60), "day");
}

/** The model a row's work was done with, as the agent stated it (R-3.6.134): its model, the models of its work, or "Model not stated". */
export function modelText(t: T, intl: IntlShape, card: AgentScorecard): string {
  const models = card.model === null ? card.models : [card.model];
  if (models.length === 0) return t("scorecard.modelNone");
  const values = { count: models.length, models: intl.formatList(models, { type: "conjunction" }) };
  return card.model === null && card.model_unstated ? t("scorecard.modelPartly", values) : t("scorecard.model", values);
}

/** A row's client and its version as one name: "claude-code 2.1.3". */
function clientName(client: string, version: string | null): string {
  return version === null ? client : `${client} ${version}`;
}

/** A row's client and its version, when the row is one client's (R-3.6.134). */
function clientText(t: T, card: AgentScorecard): string | null {
  if (card.client === null) return null;
  return t("scorecard.client", { client: clientName(card.client, card.client_version) });
}

/** The card's sentences for one agent (R-3.6.132). */
export function TrackRecordSentences({ card }: { readonly card: AgentScorecard }) {
  const t = useT();
  const intl = useIntl();
  const w = card.work;
  const sentences: string[] = [];
  sentences.push(w.taken === 0 ? t("scorecard.tookNone") : t("scorecard.took", { taken: w.taken, finished: w.finished, rate: rateText(t, intl, card.finish_rate) }));
  if (card.claim_to_done !== null) {
    const median = durationText(intl, card.claim_to_done.median_minutes);
    sentences.push(card.waiting_minutes > 0 ? t("scorecard.time", { median, waiting: durationText(intl, card.waiting_minutes) }) : t("scorecard.timeNoWait", { median }));
  }
  const parts = [
    // Counts of what happened so far, settled or not (they never drop); the rates wait (R-3.2.43).
    card.undone_count > 0 ? t("scorecard.afterwards.undone", { count: card.undone_count }) : null,
    card.reopened_count > 0 ? t("scorecard.afterwards.reopened", { count: card.reopened_count }) : null,
    card.reworked_count > 0 ? t("scorecard.afterwards.reworked", { count: card.reworked_count }) : null,
  ].filter((p): p is string => p !== null);
  sentences.push(parts.length === 0 ? t("scorecard.afterwards.none") : t("scorecard.afterwards", { list: intl.formatList(parts, { type: "conjunction" }) }));
  if (card.lint.hits > 0) sentences.push(t("scorecard.lintSentence", { count: card.lint.hits }));
  // Questions are a fact, never good or bad (agent-scorecards §3.1).
  sentences.push(t("scorecard.questions", { count: card.questions }));
  if (card.outcomes.n > 0) sentences.push(t("scorecard.outcomesSentence", { hits: card.outcomes.hits, n: card.outcomes.n }));
  // Work done outside Allmend's attribution is invisible here; say when it may be (§3.2).
  if (w.external > 0) sentences.push(t("scorecard.external", { count: w.external }));
  // As the agent stated it: nothing checks it (R-3.6.134).
  sentences.push(modelText(t, intl, card));
  sentences.push(t("scorecard.cost"));
  return <p className="scorecard__sentences">{sentences.join(" ")}</p>;
}

/** What the numbers count, and what they can't (R-3.6.132; agent-scorecards §3.2, §3.3). */
export function HowCounted() {
  const t = useT();
  return (
    <details className="scorecard__help">
      <summary>{t("scorecard.how")}</summary>
      <p>{t("scorecard.help")}</p>
    </details>
  );
}

/** Each vault's agents' stats over {@link CARD_DAYS}, for every Agents card at once. */
export type AgentRecords = Load<ReadonlyMap<VaultId, Load<Stats>>>;

/**
 * The agents' stats of each of `vaults` for the Agents cards (R-3.6.132): one request per vault
 * for all its agents, shared by the cards, not one per card (each costs the core about as much).
 */
export function useAgentRecords(vaults: readonly VaultId[]): AgentRecords {
  const core = useCore();
  const { revision } = useAppState();
  const list = [...new Set(vaults)].sort();
  return useLoad(
    () =>
      Promise.all(
        list.map((vault) =>
          core.stats(vault, { kind: "agents", days: CARD_DAYS, same_work: false }).then(
            (value): readonly [VaultId, Load<Stats>] => [vault, { status: "ready", value }],
            (raw: unknown): readonly [VaultId, Load<Stats>] => [vault, { status: "error", error: toCoreError(raw) }],
          ),
        ),
      ).then((entries) => new Map(entries)),
    [core, list.join("\n"), revision],
  );
}

/** One vault's track record for one agent on its Agents card (R-3.6.132). */
function VaultRecord({ stats, vaultName, name, several }: { readonly stats: Load<Stats>; readonly vaultName: string; readonly name: string; readonly several: boolean }) {
  const t = useT();
  if (stats.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (stats.status === "error") return <CoreErrorMessage error={stats.error} />;
  const card = stats.value.kind === "agents" ? stats.value.agents.find((a) => agentKey(a.agent.replace(/^agent:/u, "")) === agentKey(name)) : undefined;
  return (
    <div className="scorecard__vault">
      {several && <h4 className="scorecard__vault-name">{t("scorecard.inVault", { vault: vaultName })}</h4>}
      {card === undefined ? <p className="scorecard__sentences">{t("scorecard.tookNone")}</p> : <TrackRecordSentences card={card} />}
    </div>
  );
}

/** One vault's stats from the page's records: loading until they are, an error for all if they failed. */
function recordOf(records: AgentRecords, vault: VaultId): Load<Stats> {
  if (records.status !== "ready") return records;
  return records.value.get(vault) ?? { status: "loading" };
}

/** "Track record (last 30 days)" on an Agents card (R-3.6.132): per vault of the card, from the page's `records`. */
export function TrackRecord({ name, vaults, records }: { readonly name: string; readonly vaults: readonly VaultId[]; readonly records: AgentRecords }) {
  const t = useT();
  const { vaults: open } = useAppState();
  const id = useId();
  const nameOf = (v: VaultId) => open?.find((o) => o.id === v)?.name ?? v;
  return (
    <section className="agent-section scorecard" aria-labelledby={id}>
      <h3 className="agent-section__title">
        <span id={id}>{t("scorecard.title", { days: CARD_DAYS })}</span>
      </h3>
      {vaults.map((v) => (
        <VaultRecord key={v} stats={recordOf(records, v)} vaultName={nameOf(v)} name={name} several={vaults.length > 1} />
      ))}
      <HowCounted />
      <p className="agent-card__foot">
        <a href={formatHash({ section: "insights", tab: "people" })}>{t("scorecard.more")}</a>
      </p>
    </section>
  );
}

/** The comparison's columns (R-3.6.133), each a label and how a card fills its cell. */
const COLUMNS: readonly (readonly [string, MessageKey])[] = [
  ["taken", "scorecard.col.taken"],
  ["finished", "scorecard.col.finished"],
  ["handed_back", "scorecard.col.handedBack"],
  ["still_open", "scorecard.col.open"],
  ["claim_to_done", "scorecard.col.toDone"],
  ["waiting", "scorecard.col.waiting"],
  ["questions", "scorecard.col.questions"],
  ["outcomes", "scorecard.col.outcomes"],
  ["reopened", "scorecard.col.reopened"],
  ["undone", "scorecard.col.undone"],
  ["reworked", "scorecard.col.reworked"],
  ["lint", "scorecard.col.lint"],
];

/** A column's number to sort by: a rate's rate (none last), a count, a median. */
function sortValue(card: AgentScorecard, column: string): number {
  // A rate the table calls "too few to say" sorts like no rate at all, after every stated one
  // (R-3.6.133, assumed 2026-12-01, not confirmed).
  const rate = (r: Rate) => (r.show === "few" ? null : r.rate) ?? -1;
  switch (column) {
    case "taken":
      return card.work.taken;
    case "finished":
      return rate(card.finish_rate);
    case "handed_back":
      return card.work.handed_back;
    case "still_open":
      return card.work.still_open;
    case "claim_to_done":
      return card.claim_to_done?.median_minutes ?? -1;
    case "waiting":
      return card.waiting_minutes;
    case "questions":
      return card.questions;
    case "outcomes":
      return rate(card.outcomes);
    case "reopened":
      return rate(card.reopened);
    case "undone":
      return rate(card.undone);
    case "reworked":
      return rate(card.reworked);
    default:
      return rate(card.lint);
  }
}

function RateCell({ rate, pending }: { readonly rate: Rate; readonly pending?: number }) {
  const t = useT();
  const intl = useIntl();
  return (
    <td>
      <span className="scorecard__count">{t("scorecard.of", { hits: rate.hits, n: rate.n })}</span>
      <span className="scorecard__rate">{rateText(t, intl, rate)}</span>
      {pending !== undefined && pending > 0 && <span className="scorecard__pending">{t("scorecard.pending", { count: pending })}</span>}
    </td>
  );
}

function Cell({ card, column }: { readonly card: AgentScorecard; readonly column: string }) {
  const t = useT();
  const intl = useIntl();
  const number = (n: number) => <td>{intl.formatNumber(n)}</td>;
  switch (column) {
    case "taken":
      return number(card.work.taken);
    case "finished":
      return <RateCell rate={card.finish_rate} />;
    case "handed_back":
      return number(card.work.handed_back);
    case "still_open":
      return number(card.work.still_open);
    case "claim_to_done":
      return <td>{card.claim_to_done === null ? t("scorecard.noValue") : durationText(intl, card.claim_to_done.median_minutes)}</td>;
    case "waiting":
      return <td>{durationText(intl, card.waiting_minutes)}</td>;
    case "questions":
      return number(card.questions);
    case "outcomes":
      return <RateCell rate={card.outcomes} />;
    case "reopened":
      return <RateCell rate={card.reopened} pending={card.reopened_pending} />;
    case "undone":
      return <RateCell rate={card.undone} pending={card.undone_pending} />;
    case "reworked":
      return <RateCell rate={card.reworked} pending={card.reworked_pending} />;
    default:
      return <RateCell rate={card.lint} />;
  }
}

/** A group as the reader knows it: "Project web", "#ops". */
function groupName(t: T, group: string): string {
  return group.startsWith("project:") ? t("scorecard.group.project", { key: group.slice("project:".length) }) : group;
}

/** A row's name: the agent's; by model, also its model; by client, also its client and version (R-3.6.134). */
function rowName(t: T, by: ScoreBy, name: string, card: AgentScorecard): string {
  if (by === "agent") return name;
  const row = card.model === null ? t("scorecard.nameNoModel", { name }) : t("scorecard.nameModel", { name, model: card.model });
  if (by === "model") return row;
  // Rows that differ only in client version get distinct names (review question app-ui#2; assumed 2026-12-02, not confirmed).
  return card.client === null ? t("scorecard.nameNoClient", { row }) : t("scorecard.nameClient", { row, client: clientName(card.client, card.client_version) });
}

/** A row's key: its agent, model, client and client version. */
function rowKey(card: AgentScorecard): string {
  return [card.agent, card.model ?? "", card.client ?? "", card.client_version ?? ""].join("\u001f");
}

/** An agent's work per project and tag, and its finished tasks per week (R-3.6.133). */
function Breakdown({ card, name }: { readonly card: AgentScorecard; readonly name: string }) {
  const t = useT();
  return (
    <details className="scorecard__breakdown">
      <summary>{t("scorecard.breakdown", { name })}</summary>
      {card.groups.length > 0 && (
        <ul className="mini-list">
          {card.groups.map((g) => (
            <li key={g.group}>
              {groupName(t, g.group)}
              <span className="list__detail">{t("scorecard.groupCounts", { taken: g.counts.taken, finished: g.counts.finished, handedBack: g.counts.handed_back })}</span>
            </li>
          ))}
        </ul>
      )}
      <BarChart days={card.finished_per_week} title={t("scorecard.finishedPerWeek")} column={t("scorecard.col.finished")} dayColumn={t("scorecard.weekOf")} />
    </details>
  );
}

/** The comparison table and what it compares (R-3.6.133). */
export function AgentComparisonResult({ vault, stats, revision, by = "agent" }: { readonly vault: VaultId; readonly stats: Extract<Stats, { kind: "agents" }>; readonly revision: number; readonly by?: ScoreBy }) {
  const t = useT();
  const intl = useIntl();
  const nameOf = useActorName(vault, revision);
  const [sort, setSort] = useState("");
  if (stats.agents.length === 0) return <p className="section__status">{t("scorecard.noAgents")}</p>;
  // In name order of the names shown (R-3.6.133), also between rows a chosen column ties; the
  // numbers in a name by value, so claude-code 2.9.0 comes before 2.10.0 (R-3.6.134).
  const collator = new Intl.Collator(intl.locale, { numeric: true });
  const byName = (a: AgentScorecard, b: AgentScorecard) => collator.compare(rowName(t, by, nameOf(a.agent), a), rowName(t, by, nameOf(b.agent), b));
  const rows = [...stats.agents].sort((a, b) => (sort === "" ? 0 : sortValue(b, sort) - sortValue(a, sort)) || byName(a, b));
  const compared = stats.same_work;
  return (
    <>
      {compared !== null && (
        <p className="section__status">{compared.length === 0 ? t("scorecard.nothingInCommon") : t("scorecard.comparedOn", { groups: intl.formatList(compared.map((g) => groupName(t, g)), { type: "conjunction" }) })}</p>
      )}
      {compared === null && stats.agents.length > 1 && <p className="section__status">{t("scorecard.differentWork")}</p>}
      <div className="insights__filters">
        <Choice label={t("scorecard.sortBy")} value={sort} options={[{ value: "", label: t("scorecard.sort.name") }, ...COLUMNS.map(([key, label]) => ({ value: key, label: t(label) }))]} onChange={setSort} />
      </div>
      <div className="table-scroll">
        <table className="stats-table scorecard__table">
          <thead>
            <tr>
              <th scope="col">{t("scorecard.col.agent")}</th>
              {COLUMNS.map(([key, label]) => (
                <th key={key} scope="col">
                  {t(label)}
                </th>
              ))}
              {compared !== null && <th scope="col">{t("scorecard.col.compared")}</th>}
            </tr>
          </thead>
          <tbody>
            {rows.map((card) => (
              <tr key={rowKey(card)}>
                <th scope="row">
                  {nameOf(card.agent)}
                  <span className="scorecard__model">{modelText(t, intl, card)}</span>
                  {card.client !== null && <span className="scorecard__model">{clientText(t, card)}</span>}
                  <span className="scorecard__condition">{t(card.claim === "assigned" ? "agentsPage.claim.assigned" : "agentsPage.claim.unassigned")}</span>
                </th>
                {COLUMNS.map(([key]) => (
                  <Cell key={key} card={card} column={key} />
                ))}
                {compared !== null && <td>{card.coverage === null ? t("scorecard.noValue") : t("scorecard.of", { hits: card.coverage.hits, n: card.coverage.n })}</td>}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {rows.map((card) => (
        <Breakdown key={rowKey(card)} card={card} name={rowName(t, by, nameOf(card.agent), card)} />
      ))}
      <HowCounted />
      <p className="section__status">{t("stats.utcDays")}</p>
    </>
  );
}

/** "Agents' track record" on the People and agents tab (R-3.6.133), over the tab's period. */
export function AgentComparison({ vault, days }: { readonly vault: VaultId; readonly days: number }) {
  const t = useT();
  const core = useCore();
  const { revision } = useAppState();
  const headingId = useId();
  const [project, projectField] = useProjectChoice(vault);
  const [tag, setTag] = useState("");
  const [sameWork, setSameWork] = useState(true);
  const [by, setBy] = useState<ScoreBy>("agent");
  // The rows are named by the `by` they were asked with, not the choice made since: a reload
  // keeps showing the previous answer until the new one arrives.
  const stats = useLoad(
    async () => ({
      by,
      value: await core.stats(vault, { kind: "agents", days, project: project === "" ? null : project, tag: tag === "" ? null : tag, same_work: sameWork, by }),
    }),
    [core, vault, days, project, tag, sameWork, by, revision],
  );
  const byOptions: readonly { readonly value: ScoreBy; readonly label: string }[] = [
    { value: "agent", label: t("scorecard.by.agent") },
    { value: "model", label: t("scorecard.by.model") },
    { value: "client", label: t("scorecard.by.client") },
  ];
  return (
    <section className="scorecard-comparison" aria-labelledby={headingId}>
      <h2 id={headingId} className="insights__heading">
        {t("scorecard.heading")}
      </h2>
      <div className="insights__filters">
        <Choice
          label={t("scorecard.by")}
          value={by}
          options={byOptions}
          onChange={(value) => {
            setBy(byOptions.find((o) => o.value === value)?.value ?? "agent");
          }}
        />
        {projectField}
        <TagField onTag={setTag} />
        <label className="insights__check">
          <input
            type="checkbox"
            checked={sameWork}
            onChange={(event) => {
              setSameWork(event.currentTarget.checked);
            }}
          />
          {t("scorecard.sameWork")}
        </label>
      </div>
      {stats.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {stats.status === "error" && <CoreErrorMessage error={stats.error} />}
      {stats.status === "ready" && stats.value.value.kind === "agents" && (
        <AgentComparisonResult vault={vault} stats={stats.value.value} revision={revision} by={stats.value.by} />
      )}
    </section>
  );
}
