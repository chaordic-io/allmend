import { useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { QueryParseError, StatusChoice, TaskQuery, VaultScope } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { EmptyState } from "../EmptyState";
import { CoreErrorMessage } from "../CoreErrorMessage";

import { queryErrorMessage } from "../queryErrors";
import { AddTaskRow } from "../tasks/AddTaskRow";
import { rememberedStatus, rememberStatus } from "../tasks/statusMemory";
import { StatusToggle } from "../tasks/StatusToggle";
import { TaskList } from "../tasks/TaskList";
import { useLoad } from "../useLoad";

/**
 * A task list for a query, with its "Add task" row (06 "Add task"), its status toggle
 * (R-3.6.45), its empty state and errors (a view's own query may not parse).
 */
export function TaskQueryView({
  query,
  label,
  emptyTitle,
  emptyBody,
  scope: only,
  listKey,
  reschedule = false,
}: {
  readonly query: TaskQuery;
  /** The vaults to query; the app's scope (every open vault) when not given. */
  readonly scope?: VaultScope | undefined;
  readonly label: string;
  readonly emptyTitle: MessageKey;
  readonly emptyBody: MessageKey;
  /** What the list's status choice is remembered by on this device (R-3.6.45). */
  readonly listKey: string;
  /** Upcoming: a task dragged onto another day's section is rescheduled to it (R-3.6.46). */
  readonly reschedule?: boolean;
}) {
  const t = useT();
  const core = useCore();
  const app = useAppState();
  const { revision } = app;
  const scope = only ?? app.scope;
  const key = JSON.stringify(query);
  // By value: a scope given as a prop is a new object on every render.
  const scopeKey = JSON.stringify(scope);
  // Per list (R-3.6.45): another list in the same place (a project of the same key in another
  // vault) reads its own remembered choice, during render.
  const [chosen, setChosen] = useState<{ listKey: string; status: StatusChoice }>(() => ({ listKey, status: rememberedStatus(listKey) }));
  if (chosen.listKey !== listKey) setChosen({ listKey, status: rememberedStatus(listKey) });
  const status = chosen.listKey === listKey ? chosen.status : rememberedStatus(listKey);
  const setStatus = (next: StatusChoice) => {
    setChosen({ listKey, status: next });
    rememberStatus(listKey, next);
  };
  const result = useLoad(() => core.queryTasks(scope, query, status), [core, scopeKey, key, revision, status]);
  // New tasks go to the list's vault, or the one new things go to in an "All vaults" list.
  const vault = scope.kind === "vault" ? (app.vaults?.find((v) => v.id === scope.vault) ?? null) : app.vault;
  if (result.status === "loading") return <p className="section__status" role="status">{t("list.loading")}</p>;
  if (result.status === "error")
    return (
      <CoreErrorMessage error={result.error} />
    );
  const { ok, tasks = [], error, sort = [], failed = [], status_fixed: fixed, defaults } = result.value;
  const reason = (e: QueryParseError | undefined) => t(e === undefined ? "query.invalid" : queryErrorMessage(e));
  if (!ok)
    return (
      <p className="section__status section__status--error" role="alert">
        {t("query.failed", { reason: reason(error) })}
      </p>
    );
  // A vault whose query fails is named above the other vaults' tasks (R-3.6.31).
  const failures = failed.map((f) => (
    <p key={f.vault} className="section__status section__status--error" role="alert">
      {t("query.failedIn", { vault: app.vaults?.find((v) => v.id === f.vault)?.name ?? f.vault, reason: reason(f.error) })}
    </p>
  ));
  // The query's own status applies when it names one (`is:done`): no toggle then (R-3.6.45).
  const shown: StatusChoice = fixed ? "all" : status;
  // A new task is open: it is added where open tasks show, not in "Done".
  const addable = shown !== "done";
  const bar = (
    <div className="tasks__bar">
      {addable ? <AddTaskRow vault={vault} defaults={defaults} /> : <span />}
      {!fixed && <StatusToggle value={status} onChange={setStatus} />}
    </div>
  );
  if (tasks.length === 0)
    return (
      <>
        {bar}
        {failures}
        <EmptyState title={t(shown === "done" ? "tasks.emptyDone" : emptyTitle)} body={t(shown === "done" ? "tasks.emptyDoneBody" : emptyBody)} />
      </>
    );
  // Only a list in file order (no `sort:` or `group:` line) offers drag-to-reorder, so a drop
  // always changes what the user sees (R-3.6.16); and only in "To do" (R-3.6.45).
  const fileOrder = sort.length === 0 && tasks.every((row) => row.group === null) && shown === "open";
  return (
    <>
      {bar}
      {failures}
      <TaskList
        rows={tasks}
        label={label}
        reorderable={fileOrder}
        reschedule={reschedule && shown === "open"}
        {...(addable ? { addTo: { vault, defaults } } : {})}
      />
    </>
  );
}
