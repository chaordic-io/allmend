// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useState, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { Actor, ChangeEntry, HistoryFilter, Overwrite, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { EmptyState } from "../EmptyState";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { formatDateValue, formatInstant } from "../format";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { ActorName, ChangeText, changeText, EventLines, parseActor, useNamedActor, type EventWords } from "./describe";
import { GROUP_WINDOW_MS, groupChanges, type ChangeGroup } from "./group";
import { useSyncNames } from "../syncPeople";
import { useDateFormat } from "../../i18n/I18nProvider";
import { AgentMark } from "../agents/AgentMark";
import { agentHandle, agentKey, agentOptions, colorsByName, shownAgentName } from "../agents/agents";
import { useAgents } from "../agents/SharedAgents";
import { BulkUndoDialog } from "./BulkUndoDialog";
import { saveOpenEditor } from "../editor/openEditor";

/** A kind of actor, everyone, or one actor (`agent:claude`, R-3.6.83). */
type ActorFilter = NonNullable<HistoryFilter["actorKind"]> | "all" | `agent:${string}`;
const ACTOR_FILTERS = ["all", "people", "agents", "devices", "apps"] as const;
const FILTER_LABELS = {
  all: "changes.filterAll",
  people: "changes.filterPeople",
  agents: "changes.filterAgents",
  devices: "changes.filterDevices",
  apps: "changes.filterApps",
} as const;
/** The feed lists this many changes at first, and this many more each time older ones are asked for (R-3.6.23). */
export const CHANGES_PAGE = 200;

/** The name an agent is shown by in the feed: its card's display name, else its name as written (R-3.6.83). */
function shownAgent(colors: ReturnType<typeof colorsByName>, name: string): string {
  const identity = colors.get(agentKey(name));
  return shownAgentName({ name: identity?.name ?? name, label: identity?.label ?? null });
}

/** Who made changes, as the bulk undo's button and dialog name them: an agent by the name the feed shows it by (R-3.6.83). */
function useWho(colors: ReturnType<typeof colorsByName>): (actor: Actor) => string {
  const t = useT();
  // A person and a device as the vault's server names them (app-sync §3.7), as the heading does.
  const named = useNamedActor();
  return (actor) => {
    const { kind, name } = named(actor);
    return t("changes.overwrote.author", { kind, name: kind === "agent" ? shownAgent(colors, name) : name });
  };
}

/** How the feed's event lines name assignees and dates (R-3.6.89): an agent by its display name, a person by the handle written, a date in the chosen format. */
export function useEventWords(colors: ReturnType<typeof colorsByName>): EventWords {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  return {
    who: (handle) => {
      const { kind, name } = parseActor(handle);
      return kind.toLowerCase() === "agent" && name !== "" ? t("actor.agent", { name: shownAgent(colors, name) }) : handle;
    },
    date: (value) => formatDateValue(intl, value, dateFormat),
  };
}

/** One change of the feed: its time, its sentence, its task lines, its overwrite flag and Undo (also an agent's timeline's, R-3.6.92). */
export function ChangeItem({ entry, words, className }: { readonly entry: ChangeEntry; readonly words: EventWords; readonly className?: string | undefined }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const { bump } = useAppState();
  const fail = useReportError();
  return (
    <li className={className === undefined ? "change" : `change ${className}`}>
      <div className="change__head">
        <span className="change__time">{intl.formatTime(new Date(entry.at), { timeStyle: "short" })}</span>
        {!entry.reviewed && <span className="badge">{t("changes.unreviewed")}</span>}
      </div>
      <p className="change__items">
        <ChangeText entry={entry} />
      </p>
      <EventLines events={entry.events} words={words} />
      {entry.overwrote !== null && <OverwriteFlag entry={entry} overwrote={entry.overwrote} />}
      <div className="change__actions">
        {!entry.reviewed && (
          <button type="button" className="button" onClick={() => void core.acknowledge(entry.vault, [entry.id]).then(() => {
                bump();
              }, fail)}>
            {t("changes.markReviewed")}
          </button>
        )}
        <button
          type="button"
          className="button"
          disabled={!entry.undoable}
          aria-label={t("changes.undoThis", { change: changeText(t, entry) })}
          title={entry.undoable ? undefined : t("changes.cannotUndo")}
          onClick={() =>
            void core.undo(entry.vault, entry.id).then(() => {
              bump();
              toast({ text: t("changes.undone") });
            }, fail)
          }
        >
          {t("changes.undo")}
        </button>
      </div>
    </li>
  );
}

/**
 * R-3.6.72: an outside write that removed text another author added in the last few minutes
 * (R-3.3.81): "Claude (agent)’s write replaced a change by you from 14:02", with Restore, which
 * merges that text back beside what is there now (R-3.10.32); once it is back, "Restored".
 */
function OverwriteFlag({ entry, overwrote }: { readonly entry: ChangeEntry; readonly overwrote: Overwrite }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const { bump } = useAppState();
  const fail = useReportError();
  // A person and a device as the vault's server names them (app-sync §3.7), as the group's heading does.
  const named = useNamedActor();
  const [first] = overwrote.changes;
  if (first === undefined) return null;
  // The actors are worded for their place in the sentence (each locale's case, article and
  // preposition), not with the standalone labels.
  const authors = [...new Set(overwrote.changes.map((c) => c.actor))].map((a) => t("changes.overwrote.author", named(a)));
  const text = t("changes.overwrote", {
    writer: t("changes.overwrote.writer", named(entry.actor)),
    count: overwrote.changes.length,
    authors: intl.formatList(authors, { type: "conjunction" }),
    time: intl.formatTime(new Date(first.at), { timeStyle: "short" }),
  });
  return (
    <div className={`change__flag${overwrote.restored ? " change__flag--restored" : ""}`}>
      <p className="change__flag-text">{text}</p>
      {overwrote.restored ? (
        <span className="badge">{t("changes.restored")}</span>
      ) : (
        <button
          type="button"
          className="button button--primary"
          aria-label={t("changes.restoreThis", { text })}
          onClick={() =>
            void core.restore(entry.vault, entry.id).then((result) => {
              bump();
              toast({ text: t(result.merges.length > 0 ? "changes.restoredBoth" : "changes.restoredToast") });
            }, fail)
          }
        >
          {t("changes.restore")}
        </button>
      )}
    </div>
  );
}

/**
 * R-3.6.177, §Q16 (a): a live session's writes, named by everyone who wrote in it ("ana and sam"),
 * with "Undo session", which takes back exactly its changes, newest first, through the core's
 * undo of a list of changes (R-3.10.42): what was changed again since stays and is reported.
 */
function SessionGroup({ group, colors }: { readonly group: ChangeGroup; readonly colors: ReturnType<typeof colorsByName> }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const fail = useReportError();
  const { bump } = useAppState();
  // A session is one vault's (./group.ts).
  const vault = group.entries[0]?.vault;
  const names = useSyncNames();
  const [busy, setBusy] = useState(false);
  // Each person worded for their place: the heading's list (capitalised only where it starts) and
  // the Undo button's sentence (each locale's case and preposition), never the standalone labels.
  const who = (actor: Actor) => {
    const { kind, name } = parseActor(actor);
    const shown = kind === "agent" ? shownAgent(colors, name) : kind === "user" || kind === "device" ? (names.nameOf(vault, actor) ?? name) : name;
    return { kind, name: shown };
  };
  const people = intl.formatList(
    group.people.map((a, i) => t("changes.session.person", { ...who(a), first: i === 0 ? "yes" : "no" })),
    { type: "conjunction" },
  );
  const of = intl.formatList(
    group.people.map((a) => t("changes.session.of", who(a))),
    { type: "conjunction" },
  );
  const undo = async () => {
    if (vault === undefined) return;
    setBusy(true);
    try {
      // Text typed in an open editor of these notes is saved first, so the undo works on what is
      // shown and the editor never writes it back over it (E13).
      for (const path of new Set(group.entries.flatMap((e) => e.paths))) {
        const unsaved = await saveOpenEditor(vault, path);
        if (unsaved !== null) throw unsaved;
      }
      const report = await core.undoChanges(
        vault,
        group.entries.map((e) => e.id),
        false,
      );
      bump();
      const skipped = report.skipped.length;
      toast({
        text: report.undone.length === 0 ? t("changes.session.nothing") : skipped === 0 ? t("changes.session.undone") : t("changes.session.partly", { count: skipped }),
      });
    } catch (raw) {
      fail(raw);
    } finally {
      setBusy(false);
    }
  };
  return (
    <GroupFrame
      group={group}
      colors={colors}
      title={
        <>
          <span>{people}</span>
          <span className="badge">{t("changes.session.label")}</span>
        </>
      }
      action={
        <button type="button" className="button button--small" disabled={busy} aria-label={t("changes.session.undoThis", { people: of })} onClick={() => void undo()}>
          {t("changes.session.undo")}
        </button>
      }
    />
  );
}

/** A group of the feed: its title, the number of edits and files and the time, an action, its changes, and anything after them. */
function GroupFrame({
  group,
  colors,
  title,
  action,
  children,
}: {
  readonly group: ChangeGroup;
  readonly colors: ReturnType<typeof colorsByName>;
  readonly title: ReactNode;
  readonly action: ReactNode;
  readonly children?: ReactNode;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const headingId = useId();
  const words = useEventWords(colors);
  return (
    <section className="change-group" aria-labelledby={headingId}>
      <h2 id={headingId} className="change-group__title">
        {title}
        <span className="change-group__summary">
          {t("changes.groupSummary", {
            edits: group.entries.length,
            files: group.files,
            time: formatInstant(intl, group.at, dateFormat),
          })}
        </span>
      </h2>
      <div className="change-group__actions">{action}</div>
      <ul className="change-group__entries">
        {group.entries.map((entry) => (
          <ChangeItem key={entry.id} entry={entry} words={words} />
        ))}
      </ul>
      {children}
    </section>
  );
}

function Group({ group, colors }: { readonly group: ChangeGroup; readonly colors: ReturnType<typeof colorsByName> }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const who = useWho(colors)(group.actor);
  const { kind, name } = parseActor(group.actor);
  const identity = colors.get(agentKey(name));
  const agent = kind === "agent" ? shownAgent(colors, name) : null;
  const [undoing, setUndoing] = useState(false);
  // The group's oldest change is where "Undo all since" starts (R-3.6.114).
  const oldest = group.entries.at(-1)?.at ?? group.at;
  const time = formatInstant(intl, oldest, dateFormat);
  return (
    <GroupFrame
      group={group}
      colors={colors}
      title={
        agent === null ? (
          // Any vault's name: a group may span vaults (All vaults), and the Undo-all button and
          // dialog name it the same way.
          <ActorName actor={group.actor} />
        ) : (
          // An agent's mark on its colour beside its display name (R-3.6.83).
          <span>
            <AgentMark name={agent} color={identity?.color ?? null} decorative />
            {t("actor.agent", { name: agent })}
          </span>
        )
      }
      action={
        <button
          type="button"
          className="button button--small"
          aria-haspopup="dialog"
          aria-label={t("changes.bulk.undoAllFrom", { actor: who, time })}
          onClick={() => {
            setUndoing(true);
          }}
        >
          {t("changes.bulk.undoAll", { time })}
        </button>
      }
    >
      {undoing && (
        <BulkUndoDialog
          actor={group.actor}
          who={who}
          vaults={[...new Set(group.entries.map((e) => e.vault))]}
          since={oldest}
          onClose={() => {
            setUndoing(false);
          }}
        />
      )}
    </GroupFrame>
  );
}

/** 06 "Changes feed": grouped by actor and time, task-aware, with undo and review mode; `actor` starts it filtered to one agent (R-3.6.83). */
export function ChangesView({ actor: initial }: { readonly actor?: string } = {}) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { scope, revision, vaults } = useAppState();
  // Only an agent with a name is a filter: `agent:` alone starts the plain feed, as any other
  // value that names no agent does.
  const named = initial !== undefined && initial.startsWith("agent:") && initial.length > "agent:".length;
  const [actor, setActor] = useState<ActorFilter>(named ? (initial as ActorFilter) : "all");
  // The agents by name, for the filter and their marks (R-3.6.83): the app's shared list.
  const agents = useAgents();
  const colors = colorsByName(agents.status === "ready" ? agents.value : []);
  // The chosen agent as its card spells it (the core matches every spelling), else as asked for.
  const chosen = actor.startsWith("agent:") ? actor.slice("agent:".length) : null;
  const selected: ActorFilter = chosen === null ? actor : `agent:${colors.get(agentKey(chosen))?.name ?? chosen}`;
  const known = [...colors.values()];
  const unknown = chosen !== null && !colors.has(agentKey(chosen)) ? [{ name: chosen, label: null }] : [];
  const who = useWho(colors);
  const names = useSyncNames();
  const options = agentOptions(
    [...known, ...unknown].map((a) => ({ name: a.name, text: t("actor.agent", { name: shownAgentName(a) }) })),
    intl.locale,
  );
  const [unreviewedOnly, setUnreviewedOnly] = useState(false);
  // The pages shown belong to the scope they were shown in: another scope starts at its first
  // page again (R-3.6.23).
  const scopeKey = scope.kind === "all" ? "all" : `vault:${scope.vault}`;
  const [paging, setPaging] = useState({ scope: scopeKey, pages: 1 });
  const pages = paging.scope === scopeKey ? paging.pages : 1;
  const setPages = (next: number) => {
    setPaging({ scope: scopeKey, pages: next });
  };
  // The core filters (actor kind, unreviewed) before it limits, so no filtered change is pushed out
  // by others; one more than shown says whether there are older ones.
  const shown = pages * CHANGES_PAGE;
  const history = useLoad(
    () =>
      core.history(scope, {
        ...(actor === "all" ? {} : actor.startsWith("agent:") ? { actor } : { actorKind: actor as NonNullable<HistoryFilter["actorKind"]> }),
        ...(unreviewedOnly ? { unreviewed: true } : {}),
        limit: shown + 1,
      }),
    [core, scope, actor, unreviewedOnly, shown, revision],
  );

  const [undoingAll, setUndoingAll] = useState(false);
  const entries = history.status === "ready" ? history.value.slice(0, shown) : [];
  // One agent chosen: "Undo all since…" its changes in the vaults shown (R-3.6.114), from its
  // oldest change listed.
  const oneActor: Actor | null = chosen === null ? null : (selected);
  const scopeVaults: VaultId[] = scope.kind === "vault" ? [scope.vault] : (vaults ?? []).map((v) => v.id);
  const more = history.status === "ready" && history.value.length > shown;
  return (
    <>
      <div className="filters" role="group" aria-label={t("changes.filters")}>
        <label className="filters__item">
          <span>{t("changes.filterActor")}</span>
          <select
            value={selected}
            onChange={(event) => {
              setActor(event.target.value as ActorFilter);
              setPages(1);
            }}
          >
            {ACTOR_FILTERS.map((f) => (
              <option key={f} value={f}>
                {t(FILTER_LABELS[f])}
              </option>
            ))}
            {options.length > 0 && (
              <optgroup label={t("changes.filterOneAgent")}>
                {options.map((option) => (
                  <option key={option.name} value={agentHandle(option.name)}>
                    {option.text}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
        </label>
        <label className="filters__item">
          <input
            type="checkbox"
            checked={unreviewedOnly}
            onChange={(event) => {
              setUnreviewedOnly(event.target.checked);
              setPages(1);
            }}
          />
          <span>{t("changes.filterUnreviewed")}</span>
        </label>
      </div>
      {oneActor !== null && entries.length > 0 && (
        <p className="section__actions section__actions--top">
          <button
            type="button"
            className="button"
            aria-haspopup="dialog"
            onClick={() => {
              setUndoingAll(true);
            }}
          >
            {t("changes.bulk.undoSince")}
          </button>
        </p>
      )}
      {undoingAll && oneActor !== null && (
        <BulkUndoDialog
          actor={oneActor}
          who={who(oneActor)}
          vaults={scopeVaults}
          since={entries.at(-1)?.at ?? new Date().toISOString()}
          onClose={() => {
            setUndoingAll(false);
          }}
        />
      )}
      {history.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {history.status === "error" && (
        <CoreErrorMessage error={history.error} />
      )}
      {history.status === "ready" && entries.length === 0 && <EmptyState title={t("empty.changes.title")} body={t("empty.changes.body")} />}
      {groupChanges(entries, GROUP_WINDOW_MS, (vault) => names.selfOf(vault)).map((group) =>
        group.session === null ? (
          <Group key={group.entries[0]?.id ?? group.at} group={group} colors={colors} />
        ) : (
          <SessionGroup key={group.entries[0]?.id ?? group.at} group={group} colors={colors} />
        ),
      )}
      {more && (
        <button
          type="button"
          className="button"
          onClick={() => {
            setPages(pages + 1);
          }}
        >
          {t("changes.showOlder")}
        </button>
      )}
    </>
  );
}
