// SPDX-License-Identifier: AGPL-3.0-or-later
// What an agent did, on the Agents page (R-3.6.91 to R-3.6.94; docs/proposals/agents-in-the-app.md
// §3.5, step 8): the day and week sentences, the band of today's work, the last 7 days as bars, the
// timeline of its changes and reads, and polite live notices when today's counts grow.
import { useId, useMemo, useState, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { ActivityCounts, AgentActivity, AgentColor, AgentReads, ChangeEntry } from "../../core/types";
import { useRichT, useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState } from "../AppState";
import { ChangeItem, useEventWords } from "../changes/ChangesView";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { formatDayHeading } from "../format";
import { localDate } from "../tasks/dates";
import { useLoad } from "../useLoad";
import { COUNT_PARTS, LIVE_EVERY_MS, activityByAgent, anyCount, grownCounts, todayOf, type CardActivity } from "./activityCounts";
import { agentKey, colorsByName, shownAgentName, type AgentCard } from "./agents";
import { useAgents } from "./SharedAgents";

/** At most this many timeline entries; the rest are in the Changes feed (R-3.6.92). */
export const TIMELINE_LIMIT = 50;

/** The parts after a subject and its auxiliary: the band and the live notice ("Claude (agent) completed 4 tasks"). */
const PART_MESSAGES = {
  completed: "agentsPage.activity.completed",
  created: "agentsPage.activity.created",
  edited: "agentsPage.activity.edited",
  asked: "agentsPage.activity.asked",
} as const;

/**
 * The parts standing alone after a label ("Today:", "This week:", "Last 7 days:"): a noun phrase
 * where the language needs one ("4 tâches terminées", not "terminé 4 tâches").
 */
const STANDALONE_MESSAGES = {
  completed: "agentsPage.activity.alone.completed",
  created: "agentsPage.activity.alone.created",
  edited: "agentsPage.activity.alone.edited",
  asked: "agentsPage.activity.alone.asked",
} as const;

/**
 * The counts as one phrase in the UI's language ("completed 4 tasks, edited 6 notes and asked you 1
 * question"): each part with its plural, the zero ones left out, joined by the locale's list rules
 * (R-3.6.91). `standalone` words the parts to follow a label, not a subject. With `onPart`, each
 * part is a button that opens the timeline.
 */
function useWork(): (counts: ActivityCounts, standalone: boolean, onPart?: () => void) => ReactNode {
  const t = useT();
  const intl = useIntl();
  return (counts, standalone, onPart) => {
    const messages = standalone ? STANDALONE_MESSAGES : PART_MESSAGES;
    const parts = COUNT_PARTS.filter((p) => counts[p] > 0).map((p) => {
      const text = t(messages[p], { count: counts[p] });
      return onPart === undefined ? (
        text
      ) : (
        <button key={p} type="button" className="link-button" onClick={onPart}>
          {text}
        </button>
      );
    });
    return intl.formatList(parts, { type: "conjunction" });
  };
}

/** The counts as plain text, for a live notice. */
function useWorkText(): (counts: ActivityCounts) => string {
  const t = useT();
  const intl = useIntl();
  return (counts) => intl.formatList(COUNT_PARTS.filter((p) => counts[p] > 0).map((p) => t(PART_MESSAGES[p], { count: counts[p] })), { type: "conjunction" });
}

/** The agents' activity, merged per card, and when it was read. */
export interface ActivityRead {
  readonly byAgent: ReadonlyMap<string, CardActivity>;
  /** When the read was answered (ms since 1970); 0 before the first. */
  readonly at: number;
}

const NO_ACTIVITY: ActivityRead = { byAgent: new Map(), at: 0 };

/** The agents' activity of the scope, read again whenever the agents are (R-3.6.82's 15 seconds and every change). */
export function useAgentActivity(): ActivityRead {
  const core = useCore();
  const { scope } = useAppState();
  const agents = useAgents();
  const load = useLoad<{ readonly list: readonly AgentActivity[]; readonly at: number }>(
    () => core.agentActivity(scope).then((list) => ({ list, at: Date.now() })),
    [core, scope, agents],
  );
  return useMemo(() => (load.status === "ready" ? { byAgent: activityByAgent(load.value.list), at: load.value.at } : NO_ACTIVITY), [load]);
}

/** The band above the cards: one sentence per agent that did something today, none when nobody did (R-3.6.91). */
export function TodayBand({ cards, activity }: { readonly cards: readonly AgentCard[]; readonly activity: ReadonlyMap<string, CardActivity> }) {
  const t = useT();
  const rich = useRichT();
  const work = useWork();
  const busy = cards.flatMap((card) => {
    const today = todayOf(activity.get(agentKey(card.name)));
    return anyCount(today) ? [{ card, today }] : [];
  });
  if (busy.length === 0) return null;
  return (
    <section className="agents-today" aria-label={t("agentsPage.activity.bandLabel")}>
      {busy.map(({ card, today }) => (
        <p key={card.name}>{rich("agentsPage.activity.band", { name: t("actor.agent", { name: shownAgentName(card) }), work: work(today, false) })}</p>
      ))}
    </section>
  );
}

/** A card's today and this week, its bars and its timeline (R-3.6.91 to R-3.6.93). */
export function CardActivitySection({ card, activity }: { readonly card: AgentCard; readonly activity: CardActivity | undefined }) {
  const t = useT();
  const rich = useRichT();
  const work = useWork();
  const [open, setOpen] = useState(false);
  const summaryId = useId();
  // A count opens the timeline and takes the reader there (R-3.6.91).
  const show = () => {
    setOpen(true);
    document.getElementById(summaryId)?.focus();
  };
  const today = todayOf(activity);
  const week = activity?.week;
  return (
    <div className="agent-activity">
      <p className="agent-activity__line">{anyCount(today) ? rich("agentsPage.activity.today", { work: work(today, true, show) }) : t("agentsPage.activity.none")}</p>
      {week !== undefined && anyCount(week) && <p className="agent-activity__line">{rich("agentsPage.activity.week", { work: work(week, true, show) })}</p>}
      {activity !== undefined && <Bars activity={activity} color={card.color} />}
      <details
        className="agent-timeline"
        open={open}
        onToggle={(event) => {
          setOpen(event.currentTarget.open);
        }}
      >
        <summary id={summaryId}>{t("agentsPage.timeline.title")}</summary>
        {open && <Timeline card={card} since={activity?.days[0]?.day} />}
      </details>
    </div>
  );
}

const BAR_SERIES = ["completed", "created", "edited"] as const;
const LEGEND = {
  completed: "agentsPage.bars.completed",
  created: "agentsPage.bars.created",
  edited: "agentsPage.bars.edited",
} as const;

/**
 * The last 7 days as bars (R-3.6.93): per day, tasks completed (solid), tasks created (hatched)
 * and notes edited (outlined), in the agent's colour. The drawing is hidden from assistive
 * technology; a sentence stands for it, and "Show as a table" gives the numbers.
 */
function Bars({ activity, color }: { readonly activity: CardActivity; readonly color: AgentColor }) {
  const t = useT();
  const rich = useRichT();
  const intl = useIntl();
  const work = useWork();
  const pattern = useId();
  const max = Math.max(1, ...activity.days.flatMap((d) => BAR_SERIES.map((s) => d[s])));
  const total = activity.days.reduce<ActivityCounts>(
    (sum, d) => ({ completed: sum.completed + d.completed, created: sum.created + d.created, edited: sum.edited + d.edited, asked: sum.asked + d.asked }),
    { completed: 0, created: 0, edited: 0, asked: 0 },
  );
  const dayName = (day: string) => intl.formatDate(new Date(`${day}T00:00:00Z`), { timeZone: "UTC", weekday: "short" });
  const HEIGHT = 64;
  return (
    <div className="agent-bars" style={{ "--agent-bar": `var(--agent-${color})` } as React.CSSProperties}>
      <svg className="agent-bars__chart" viewBox={`0 0 ${String(activity.days.length * 40)} 92`} aria-hidden="true" focusable="false">
        <defs>
          <pattern id={pattern} width="4" height="4" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
            <rect width="4" height="4" fill="none" />
            <line x1="0" y1="0" x2="0" y2="4" stroke="currentColor" strokeWidth="2" />
          </pattern>
        </defs>
        {activity.days.map((d, i) =>
          BAR_SERIES.map((series, j) => {
            const h = (HEIGHT * d[series]) / max;
            const x = i * 40 + 6 + j * 10;
            const y = 4 + HEIGHT - h;
            return series === "completed" ? (
              <rect key={`${d.day}-${series}`} x={x} y={y} width="8" height={h} fill="currentColor" />
            ) : series === "created" ? (
              <rect key={`${d.day}-${series}`} x={x} y={y} width="8" height={h} fill={`url(#${pattern})`} stroke="currentColor" strokeWidth="1" />
            ) : (
              <rect key={`${d.day}-${series}`} x={x + 0.5} y={y} width="7" height={h} fill="none" stroke="currentColor" strokeWidth="1" />
            );
          }),
        )}
        {activity.days.map((d, i) => (
          <text key={d.day} x={i * 40 + 20} y="86" textAnchor="middle" className="agent-bars__day">
            {dayName(d.day)}
          </text>
        ))}
      </svg>
      <ul className="agent-bars__legend">
        {BAR_SERIES.map((series) => (
          <li key={series}>
            <span className={`agent-bars__swatch agent-bars__swatch--${series}`} aria-hidden="true" />
            {t(LEGEND[series])}
          </li>
        ))}
      </ul>
      <p className="agent-bars__summary">{anyCount(total) ? rich("agentsPage.bars.summary", { work: work(total, true) }) : t("agentsPage.bars.none")}</p>
      <details className="agent-bars__table">
        <summary>{t("agentsPage.bars.table")}</summary>
        <table>
          <thead>
            <tr>
              <th scope="col">{t("agentsPage.bars.day")}</th>
              {BAR_SERIES.map((series) => (
                <th key={series} scope="col">
                  {t(LEGEND[series])}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {activity.days.map((d) => (
              <tr key={d.day}>
                <th scope="row">{formatDayHeading(intl, d.day)}</th>
                {BAR_SERIES.map((series) => (
                  <td key={series}>{intl.formatNumber(d[series])}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </div>
  );
}

type TimelineItem =
  | { readonly kind: "change"; readonly at: number; readonly entry: ChangeEntry }
  | { readonly kind: "reads"; readonly at: number; readonly group: AgentReads };

/**
 * An agent's timeline (R-3.6.92): its changes of the last 7 days, each as the Changes feed shows
 * it, and its reads through Allmend, newest first, grouped by day; at most {@link TIMELINE_LIMIT},
 * then "See its changes". Entries new since the last read slide in.
 */
function Timeline({ card, since: firstDay }: { readonly card: AgentCard; readonly since: string | undefined }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { scope } = useAppState();
  const agents = useAgents();
  const words = useEventWords(colorsByName(agents.status === "ready" ? agents.value : []));
  const actor = `agent:${card.name}`;
  const load = useLoad(() => {
    // From the first of the 7 days, local midnight; without them, 7 days back from now.
    const since = (firstDay === undefined ? new Date(Date.now() - 7 * 86_400_000) : new Date(`${firstDay}T00:00:00`)).toISOString();
    return Promise.all([core.history(scope, { actor, since, limit: TIMELINE_LIMIT + 1 }), core.agentReads(scope, { actor, since })]);
    // `agents` is read again on every change and every 15 seconds (R-3.6.82): the timeline follows
    // it, once per read.
  }, [core, scope, actor, firstDay, agents]);
  const items: TimelineItem[] =
    load.status === "ready"
      ? [
          ...load.value[0].map((entry) => ({ kind: "change" as const, at: Date.parse(entry.at), entry })),
          ...load.value[1].map((group) => ({ kind: "reads" as const, at: Date.parse(group.reads.at(-1)?.time ?? ""), group })),
        ].sort((a, b) => b.at - a.at)
      : [];
  const shown = items.slice(0, TIMELINE_LIMIT);
  // A read group is one actor's, task's and day's in one vault: several vaults can each have one.
  const keyOf = (item: TimelineItem) => (item.kind === "change" ? item.entry.id : `${item.group.vault}:${item.group.day}:${item.group.task ?? ""}:${item.group.actor}`);
  // What the previous read showed, so entries new since then slide in (R-3.6.94): kept per read,
  // adjusted while rendering when a new read arrives (no effect, no ref read in render).
  const loaded = load.status === "ready" ? load.value : null;
  const [seen, setSeen] = useState<{ readonly of: unknown; readonly before: ReadonlySet<string> | null; readonly now: ReadonlySet<string> }>({ of: null, before: null, now: new Set() });
  if (loaded !== null && seen.of !== loaded) {
    setSeen({ of: loaded, before: seen.of === null ? null : seen.now, now: new Set(shown.map(keyOf)) });
  }
  const previous = seen.before;
  if (load.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (load.status === "error") return <CoreErrorMessage error={load.error} />;
  if (shown.length === 0) return <p className="detail__empty">{t("agentsPage.timeline.empty")}</p>;
  const days: { day: string; items: TimelineItem[] }[] = [];
  for (const item of shown) {
    const day = localDate(new Date(item.at));
    const last = days.at(-1);
    if (last?.day === day) last.items.push(item);
    else days.push({ day, items: [item] });
  }
  return (
    <div className="agent-timeline__days">
      {days.map(({ day, items: dayItems }) => (
        <section key={day} className="agent-timeline__day" aria-label={formatDayHeading(intl, day)}>
          <h3 className="agent-timeline__heading">{formatDayHeading(intl, day)}</h3>
          <ul className="change-group__entries">
            {dayItems.map((item) => {
              const isNew = previous !== null && !previous.has(keyOf(item));
              return item.kind === "change" ? (
                <ChangeItem key={keyOf(item)} entry={item.entry} words={words} className={isNew ? "agent-timeline__new" : undefined} />
              ) : (
                <li key={keyOf(item)} className={`change agent-timeline__reads${isNew ? " agent-timeline__new" : ""}`}>
                  <ReadsItem group={item.group} />
                </li>
              );
            })}
          </ul>
        </section>
      ))}
      {items.length > TIMELINE_LIMIT && (
        <p className="agent-card__foot">
          <a href={formatHash({ section: "changes", actor })}>{t("agentsPage.changes")}</a>
        </p>
      )}
    </div>
  );
}

/** One task's reads on one day: "Read 2 notes and 1 task for “Draft the shortlist”", expanding to what was read (R-3.6.92). */
function ReadsItem({ group }: { readonly group: AgentReads }) {
  const t = useT();
  const intl = useIntl();
  const notes = [...new Set(group.reads.flatMap((r) => (r.path === null ? [] : [r.path])))];
  const tasks = [...new Set(group.reads.flatMap((r) => (r.path === null && r.id !== null ? [r.id] : [])))];
  const what = intl.formatList(
    [...(notes.length > 0 ? [t("agentsPage.timeline.notes", { count: notes.length })] : []), ...(tasks.length > 0 ? [t("agentsPage.timeline.tasks", { count: tasks.length })] : [])],
    { type: "conjunction" },
  );
  const task = group.task_title ?? group.task;
  const text = task === null ? t("agentsPage.timeline.readLoose", { what }) : t("agentsPage.timeline.read", { what, task });
  return (
    <details>
      <summary>{text}</summary>
      <ul className="agent-timeline__paths">
        {[...notes, ...tasks].map((item) => (
          <li key={item}>{item}</li>
        ))}
      </ul>
    </details>
  );
}

/** What the live notice has said per agent: today's counts it last spoke from, and when. */
type Said = ReadonlyMap<string, { readonly counts: ActivityCounts; readonly at: number }>;

/** A live notice: its words, and which notice it is, so the same words said again are a new one. */
export interface LiveNotice {
  readonly text: string;
  readonly id: number;
}

/**
 * The live notice (R-3.6.94): when an agent's counts for today grow between two reads, what grew,
 * said politely at most once per {@link LIVE_EVERY_MS} per agent; growth held back by that limit
 * is said with the next notice. Nothing on the first read, which sets every card's baseline (none
 * for a card with no activity yet, so its first work is said); a card that first shows in a later
 * read gets its baseline silently. Worked out when a new read arrives, from that read's time,
 * while rendering. Each notice has a new `id`, so one with the same words as the last is still
 * said (render it keyed by `id`).
 */
export function useLiveNotice(cards: readonly AgentCard[], activity: ActivityRead): LiveNotice {
  const t = useT();
  const workText = useWorkText();
  const [state, setState] = useState<{ readonly of: ActivityRead | null; readonly said: Said; readonly notice: LiveNotice }>({ of: null, said: new Map(), notice: { text: "", id: 0 } });
  if (activity.at !== 0 && state.of !== activity) {
    const said = new Map(state.said);
    const parts: string[] = [];
    for (const card of cards) {
      const key = agentKey(card.name);
      const today = todayOf(activity.byAgent.get(key));
      const last = said.get(key);
      if (last === undefined) {
        said.set(key, { counts: today, at: 0 });
        continue;
      }
      const grown = grownCounts(last.counts, today);
      if (grown === null) {
        // A fall (an undo, a new day) moves the baseline down, so the next growth is counted from it.
        said.set(key, { counts: today, at: last.at });
        continue;
      }
      if (activity.at - last.at < LIVE_EVERY_MS) continue;
      parts.push(t("agentsPage.activity.live", { name: t("actor.agent", { name: shownAgentName(card) }), work: workText(grown) }));
      said.set(key, { counts: today, at: activity.at });
    }
    setState({ of: activity, said, notice: parts.length > 0 ? { text: parts.join(" "), id: state.notice.id + 1 } : state.notice });
  }
  return state.notice;
}
