// SPDX-License-Identifier: AGPL-3.0-or-later
// The Agents page (R-3.6.82; docs/proposals/agents-in-the-app.md §3.3, step 4): every agent known
// in the vaults shown, each a card with what it is working on, what waits on you, its stale
// claims and what it has been given, its claim mode and when it was last used on this device.
import { useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { AgentMount, AgentSummary, ClaimMode, TaskRow, WaitingDecision } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { useDateFormat } from "../../i18n/I18nProvider";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { EmptyState } from "../EmptyState";
import { formatAgo, GLYPHS } from "../format";
import { useToast } from "../Toast";
import { refOf } from "../tasks/useTaskActions";
import { AgentMark } from "./AgentMark";
import { AgentIdentityDialog } from "./AgentIdentityDialog";
import { StarterTasks } from "./StarterTasks";
import { useNow } from "./useNow";
import { useAgents } from "./SharedAgents";
import { agentHandle, agentKey, groupAgents, shownAgentName, type AgentCard } from "./agents";
import type { CardActivity } from "./activityCounts";
import { CardActivitySection, TodayBand, useAgentActivity, useLiveNotice } from "./Activity";
import { lastCheck } from "./sandboxChecks";
import { TrackRecord, useAgentRecords, type AgentRecords } from "../insights/Scorecards";

/** How often the page reads the agents again while it is open, for "last used" (R-3.6.82). */
export const AGENTS_REFRESH_MS = 15_000;

const CLAIM_LABELS: Readonly<Record<ClaimMode, MessageKey>> = {
  assigned: "agentsPage.claim.assigned",
  unassigned: "agentsPage.claim.unassigned",
};

/** A task as a link to its line in its note, with where it is. */
function TaskLink({ row }: { readonly row: TaskRow }) {
  const t = useT();
  const inVault = useInVault();
  return (
    <>
      <a className="agent-task__title" href={formatHash({ section: "notes", path: row.path, line: row.line, ...inVault(row.vault) })}>
        {row.title}
      </a>
      <span className="agent-task__detail">{row.project === null ? t("task.from", { note: row.note_title }) : row.project.title}</span>
    </>
  );
}

/** One task of a section: its link, and what the section says of it. */
function TaskItem({ row, children }: { readonly row: TaskRow; readonly children?: React.ReactNode }) {
  return (
    <li className="agent-task">
      <TaskLink row={row} />
      {children}
    </li>
  );
}

const rowKey = (row: TaskRow) => `${row.vault}:${row.path}:${String(row.line)}`;

function More({ shown, count }: { readonly shown: number; readonly count: number }) {
  const t = useT();
  return count > shown ? <li className="agent-task__detail">{t("agentsPage.more", { count: count - shown })}</li> : null;
}

function Section({ title, count, modifier, children }: { readonly title: string; readonly count: number; readonly modifier?: string; readonly children: React.ReactNode }) {
  const id = useId();
  return (
    <section className={`agent-section${modifier === undefined ? "" : ` agent-section--${modifier}`}`} aria-labelledby={id}>
      <h3 className="agent-section__title">
        {/* The region is named by the title; the heading reads with its count. */}
        <span id={id}>{title}</span>
        <span className="agent-section__count">{count}</span>
      </h3>
      {children}
    </section>
  );
}

function Working({ rows, count, now }: { readonly rows: readonly TaskRow[]; readonly count: number; readonly now: number }) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  return (
    <Section title={t("agentsPage.working")} count={count}>
      <ul className="agent-tasks">
        {rows.map((row) => (
          <TaskItem key={rowKey(row)} row={row}>
            {typeof row.hold?.since === "string" && <span className="agent-task__detail">{t("agentsPage.takenAt", { time: formatAgo(intl, row.hold.since, now, preference) })}</span>}
          </TaskItem>
        ))}
        <More shown={rows.length} count={count} />
      </ul>
    </Section>
  );
}

function Waiting({ decisions, count }: { readonly decisions: readonly WaitingDecision[]; readonly count: number }) {
  const t = useT();
  const intl = useIntl();
  const inVault = useInVault();
  return (
    <Section title={t("agentsPage.waiting")} count={count} modifier="waiting">
      <ul className="agent-tasks">
        {decisions.map(({ decision, waiting }) => (
          <li key={rowKey(decision)} className="agent-task">
            <TaskLink row={decision} />
            <span className="agent-task__detail">{t("agentsPage.holdsUp", { tasks: intl.formatList(waiting.map((w) => w.title), { type: "conjunction" }) })}</span>
            {/* The decision opens where it is answered: ticking it asks what was decided (R-3.6.71). */}
            <a
              className="button agent-task__action"
              href={formatHash({ section: "notes", path: decision.path, line: decision.line, ...inVault(decision.vault) })}
              aria-label={t("agentsPage.answerThis", { title: decision.title })}
            >
              {t("agentsPage.answer")}
            </a>
          </li>
        ))}
        <More shown={decisions.length} count={count} />
      </ul>
    </Section>
  );
}

function Stale({ rows, count }: { readonly rows: readonly TaskRow[]; readonly count: number }) {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  const fail = useReportError();
  const { bump } = useAppState();
  return (
    <Section title={t("agentsPage.stale")} count={count}>
      <ul className="agent-tasks">
        {rows.map((row) => (
          <TaskItem key={rowKey(row)} row={row}>
            <button
              type="button"
              className="button agent-task__action"
              aria-label={t("agentsPage.releaseThis", { title: row.title })}
              onClick={() =>
                void core.applyOps(row.vault, [{ kind: "release_claim", task: refOf(row) }]).then(() => {
                  bump();
                  toast({ text: t("agentsPage.released") });
                }, fail)
              }
            >
              {t("task.releaseClaim")}
            </button>
          </TaskItem>
        ))}
        <More shown={rows.length} count={count} />
      </ul>
    </Section>
  );
}

function Assigned({ rows, count }: { readonly rows: readonly TaskRow[]; readonly count: number }) {
  const t = useT();
  return (
    <Section title={t("agentsPage.assigned")} count={count}>
      <ul className="agent-tasks">
        {rows.map((row) => (
          <TaskItem key={rowKey(row)} row={row} />
        ))}
        <More shown={rows.length} count={count} />
      </ul>
    </Section>
  );
}

/** The claim mode of the agent in one vault (R-3.3.79), written to that vault's `config.toml`. */
function ClaimSetting({ entry, several }: { readonly entry: AgentSummary; readonly several: boolean }) {
  const t = useT();
  const core = useCore();
  const fail = useReportError();
  const { bump, vaults } = useAppState();
  const vaultName = vaults?.find((v) => v.id === entry.vault)?.name ?? entry.vault;
  return (
    <label>
      <span>{several ? t("agentsPage.claimIn", { vault: vaultName }) : t("agentsPage.claim")}</span>
      <select
        value={entry.claim}
        onChange={(event) => {
          void core.setAgent(entry.vault, entry.name, { claim: event.target.value as ClaimMode }).then(() => {
            bump();
          }, fail);
        }}
      >
        {(["assigned", "unassigned"] as const).map((mode) => (
          <option key={mode} value={mode}>
            {t(CLAIM_LABELS[mode])}
          </option>
        ))}
      </select>
    </label>
  );
}

/** The names of the mounts a sandbox or VM reaches the vault through, never translated. */
const MOUNT_NAMES: Readonly<Partial<Record<AgentMount, string>>> = { fuse: "FUSE", "9p": "9P" };

/**
 * The card's quiet note when its agent reached the vault through a FUSE or 9P mount, as in a
 * sandbox or a VM (R-3.6.82, R-3.3.83), with what its last sandbox check on this device found
 * (R-3.3.93): "not checked" until one ran (Q-7.2, assumed); a lock that isn't shared is said with its
 * fix, not blocked (Q-7.1, assumed). Nothing for a local folder or an unknown one.
 */
function SandboxNote({ card }: { readonly card: AgentCard }) {
  const t = useT();
  const mount = card.presence?.mount ?? null;
  const name = mount === null ? undefined : MOUNT_NAMES[mount];
  if (name === undefined) return null;
  const check = lastCheck(
    card.entries.map((e) => e.vault),
    card.name,
  );
  const state =
    check === null
      ? t("agentsPage.check.none")
      : check.allPass
        ? t("agentsPage.check.ok")
        : check.locksShared
          ? t("agentsPage.check.problem")
          : t("agentsPage.check.locks");
  return (
    <p className="agent-card__note">
      {t("agentsPage.mount", { mount: name })}
      {GLYPHS.separator}
      {state}
    </p>
  );
}

function Card({ card, activity, records }: { readonly card: AgentCard; readonly activity: CardActivity | undefined; readonly records: AgentRecords }) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  const headingId = useId();
  const [editing, setEditing] = useState(false);
  const name = shownAgentName(card);
  const now = useNow();
  const presence = card.presence;
  const seen = presence === null ? "" : formatAgo(intl, presence.last_seen, now, preference);
  const used =
    presence === null
      ? [t("agentsPage.notUsed")]
      : [
          presence.client === null ? t("agentsPage.lastUsed", { time: seen }) : t("agentsPage.lastUsedVia", { time: seen, client: presence.client }),
          ...(presence.read_only ? [t("agents.access.read")] : []),
        ];
  const idle = card.counts.working + card.counts.waiting + card.counts.stale + card.counts.assigned === 0;
  return (
    <li>
      <article className="agent-card" aria-labelledby={headingId}>
        <div className="agent-card__head">
          <AgentMark name={name} color={card.color} large decorative />
          <div className="agent-card__who">
            <h2 id={headingId} className="agent-card__name">
              {t("actor.agent", { name })}
            </h2>
            <p className="agent-card__meta">
              {[
                // The handle tasks are assigned to, when the display name hides it.
                ...(card.label === null ? [] : [agentHandle(card.name)]),
                ...used,
                ...(card.lastChange === null ? [] : [t("agentsPage.lastChange", { time: formatAgo(intl, card.lastChange, now, preference) })]),
              ].join(GLYPHS.separator)}
            </p>
            <SandboxNote card={card} />
          </div>
          <button
            type="button"
            className="button"
            aria-label={t("agentsPage.identityOf", { name })}
            onClick={() => {
              setEditing(true);
            }}
          >
            {t("agentsPage.identity")}
          </button>
        </div>
        <CardActivitySection card={card} activity={activity} />
        <div className="agent-card__settings">
          {card.entries.map((entry) => (
            <ClaimSetting key={entry.vault} entry={entry} several={card.entries.length > 1} />
          ))}
        </div>
        {card.counts.waiting > 0 && <Waiting decisions={card.waiting} count={card.counts.waiting} />}
        {card.counts.working > 0 && <Working rows={card.working} count={card.counts.working} now={now} />}
        {card.counts.stale > 0 && <Stale rows={card.stale} count={card.counts.stale} />}
        {card.counts.assigned > 0 && <Assigned rows={card.assigned} count={card.counts.assigned} />}
        {idle && <p className="agent-card__idle">{t("agentsPage.idle")}</p>}
        <TrackRecord name={card.name} vaults={card.entries.map((e) => e.vault)} records={records} />
        <p className="agent-card__foot">
          <a href={formatHash({ section: "changes", actor: `agent:${card.name}` })}>{t("agentsPage.changes")}</a>
        </p>
      </article>
      {editing && (
        <AgentIdentityDialog
          card={card}
          onClose={() => {
            setEditing(false);
          }}
        />
      )}
    </li>
  );
}

export function AgentsView() {
  const t = useT();
  const agents = useAgents(AGENTS_REFRESH_MS);
  const activity = useAgentActivity();
  const cards = agents.status === "ready" ? groupAgents(agents.value) : [];
  const notice = useLiveNotice(cards, activity);
  const records = useAgentRecords(cards.flatMap((card) => card.entries.map((e) => e.vault)));
  if (agents.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (agents.status === "error") return <CoreErrorMessage error={agents.error} />;
  if (cards.length === 0)
    return (
      <>
        <EmptyState title={t("agentsPage.emptyTitle")} body={t("agentsPage.emptyBody")} />
        <p className="section__actions">
          <a href={formatHash({ section: "settings" })}>{t("agentsPage.connect")}</a>
        </p>
        <StarterTasks />
      </>
    );
  return (
    <>
      <TodayBand cards={cards} activity={activity.byAgent} />
      {/* What grew while the page is open (R-3.6.94): said politely, never as a toast. */}
      <p className="visually-hidden" aria-live="polite">
        {/* A new element per notice: the same words again are still a change to say (WCAG 4.1.3). */}
        <span key={notice.id}>{notice.text}</span>
      </p>
      <ul className="agent-cards" aria-label={t("agentsPage.list")}>
        {cards.map((card) => (
          <Card key={card.name} card={card} activity={activity.byAgent.get(agentKey(card.name))} records={records} />
        ))}
      </ul>
    </>
  );
}
