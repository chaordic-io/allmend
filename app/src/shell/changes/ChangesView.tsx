import { useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { ChangeEntry, HistoryFilter, Overwrite } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { EmptyState } from "../EmptyState";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { formatInstant } from "../format";
import { useToast } from "../Toast";
import { useLoad } from "../useLoad";
import { ActorName, ChangeText, changeText, parseActor } from "./describe";
import { groupChanges, type ChangeGroup } from "./group";
import { useDateFormat } from "../../i18n/I18nProvider";

type ActorFilter = NonNullable<HistoryFilter["actorKind"]> | "all";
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

function Entry({ entry }: { readonly entry: ChangeEntry }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const toast = useToast();
  const { bump } = useAppState();
  const fail = useReportError();
  return (
    <li className="change">
      <div className="change__head">
        <span className="change__time">{intl.formatTime(new Date(entry.at), { timeStyle: "short" })}</span>
        {!entry.reviewed && <span className="badge">{t("changes.unreviewed")}</span>}
      </div>
      <p className="change__items">
        <ChangeText entry={entry} />
      </p>
      {entry.overwrote !== null && <OverwriteFlag entry={entry} overwrote={entry.overwrote} />}
      <div className="change__actions">
        {!entry.reviewed && (
          <button type="button" className="button" onClick={() => void core.acknowledge(entry.vault, [entry.id]).then(bump, fail)}>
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
  const [first] = overwrote.changes;
  if (first === undefined) return null;
  // The actors are worded for their place in the sentence (each locale's case, article and
  // preposition), not with the standalone labels.
  const authors = [...new Set(overwrote.changes.map((c) => c.actor))].map((a) => t("changes.overwrote.author", parseActor(a)));
  const text = t("changes.overwrote", {
    writer: t("changes.overwrote.writer", parseActor(entry.actor)),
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

function Group({ group }: { readonly group: ChangeGroup }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const headingId = useId();
  return (
    <section className="change-group" aria-labelledby={headingId}>
      <h2 id={headingId} className="change-group__title">
        <ActorName actor={group.actor} />
        <span className="change-group__summary">
          {t("changes.groupSummary", { edits: group.entries.length, files: group.files, time: formatInstant(intl, group.at, dateFormat) })}
        </span>
      </h2>
      <ul className="change-group__entries">
        {group.entries.map((entry) => (
          <Entry key={entry.id} entry={entry} />
        ))}
      </ul>
    </section>
  );
}

/** 06 "Changes feed": grouped by actor and time, task-aware, with undo and review mode. */
export function ChangesView() {
  const t = useT();
  const core = useCore();
  const { scope, revision } = useAppState();
  const [actor, setActor] = useState<ActorFilter>("all");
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
    () => core.history(scope, { ...(actor === "all" ? {} : { actorKind: actor }), ...(unreviewedOnly ? { unreviewed: true } : {}), limit: shown + 1 }),
    [core, scope, actor, unreviewedOnly, shown, revision],
  );

  const entries = history.status === "ready" ? history.value.slice(0, shown) : [];
  const more = history.status === "ready" && history.value.length > shown;
  return (
    <>
      <div className="filters" role="group" aria-label={t("changes.filters")}>
        <label className="filters__item">
          <span>{t("changes.filterActor")}</span>
          <select
            value={actor}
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
      {history.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {history.status === "error" && (
        <CoreErrorMessage error={history.error} />
      )}
      {history.status === "ready" && entries.length === 0 && <EmptyState title={t("empty.changes.title")} body={t("empty.changes.body")} />}
      {groupChanges(entries).map((group) => (
        <Group key={group.entries[0]?.id ?? group.at} group={group} />
      ))}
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
