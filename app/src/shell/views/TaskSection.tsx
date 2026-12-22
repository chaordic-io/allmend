// SPDX-License-Identifier: AGPL-3.0-or-later
import { useMemo, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { AssignChoice, QueryParseError, StatusChoice, TaskQuery, VaultScope } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { useAppState, useScopedRevision } from "../AppState";
import { EmptyState } from "../EmptyState";
import { CoreErrorMessage } from "../CoreErrorMessage";

import { queryErrorMessage } from "../queryErrors";
import { AddTaskRow } from "../tasks/AddTaskRow";
import { rememberedAssign, rememberAssign, rememberedStatus, rememberStatus } from "../tasks/statusMemory";
import { AssignFilter } from "../tasks/AssignFilter";
import { assigneeLabel } from "../people/people";
import { STATUS_LABELS, StatusToggle } from "../tasks/StatusToggle";
import { TaskList } from "../tasks/TaskList";
import { useLoad } from "../useLoad";
import { GLYPHS } from "../format";
import { useRegisterPrintable, type Printable } from "../print/printing";
import { TaskListPrint } from "../print/PrintViews";
import { usePrintItems } from "../print/usePrint";
import { RowMenu, type MenuItem } from "../tasks/RowMenu";
import { meAwaited, meOver, useSyncNames } from "../syncPeople";

/**
 * A task list for a query, with its "Add task" row (06 "Add task"), its status toggle
 * (R-3.6.45), its "Assigned to" choice (R-3.6.68), its empty state and errors (a view's own
 * query may not parse).
 */
export function TaskQueryView({
  query,
  label,
  emptyTitle,
  emptyBody,
  scope: only,
  listKey,
  reschedule = false,
  printable = false,
  menuItems = [],
}: {
  readonly query: TaskQuery;
  /** The vaults to query; the app's scope (every open vault) when not given. */
  readonly scope?: VaultScope | undefined;
  readonly label: string;
  readonly emptyTitle: MessageKey;
  readonly emptyBody: MessageKey;
  /** What the list's status choice is remembered by on this device (R-3.6.45). */
  readonly listKey: string;
  /** Upcoming: a task dragged onto another day's section is rescheduled to it (R-3.6.46); in To do every day from today is headed, days without tasks too (R-3.6.30). */
  readonly reschedule?: boolean;
  /** The list a place shows (not a `query` block in a note): it is what Print prints (R-3.6.52). */
  readonly printable?: boolean;
  /** The place's own lines at the top of the list's "…" menu (a view's "Bookmark", R-3.6.105). */
  readonly menuItems?: readonly MenuItem[];
}) {
  const t = useT();
  const core = useCore();
  const app = useAppState();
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
  // R-3.6.68: the "Assigned to" choice, remembered per list as the status choice is.
  const [assigned, setAssigned] = useState<{ listKey: string; assign: AssignChoice | null }>(() => ({ listKey, assign: rememberedAssign(listKey) }));
  if (assigned.listKey !== listKey) setAssigned({ listKey, assign: rememberedAssign(listKey) });
  const assign = assigned.listKey === listKey ? assigned.assign : rememberedAssign(listKey);
  const setAssign = (next: AssignChoice | null) => {
    setAssigned({ listKey, assign: next });
    rememberAssign(listKey, next);
  };
  const assignKey = JSON.stringify(assign);
  // Over one vault, a change in another reloads none of these (R-3.6.154).
  const notesRev = useScopedRevision(scope, "notes");
  const handles = useLoad(() => core.listAssignees(scope), [core, scopeKey, notesRev]);
  // The names the "Assigned to" options show (R-3.6.68, R-3.6.122).
  const peopleRev = useScopedRevision(scope, "settings", "notes");
  const people = useLoad(() => core.people(scope), [core, scopeKey, peopleRev]);
  // The whole request the rows were asked for with (its scope, the query, the status and
  // "Assigned to" choices), carried with them: the previous rows stay shown while the next ones
  // load, also after moving to another list this view shows, so the list starts anew only once the
  // new request's rows are in (R-3.6.67). A reload of the same request (`revision`) is no new start.
  // The list itself is left out: it is no dependency of the load, so a list that changes alone
  // would leave the rows' start behind; TaskList starts anew on a new `listKey` by itself.
  const start = JSON.stringify([scopeKey, key, status, assignKey]);
  const tasksRev = useScopedRevision(scope, "notes", "files", "projects", "settings");
  // "Me" is the app's person: in vaults on a sync server, the account's member handle there
  // (app-sync §Q7), asked for as that handle, since the core knows no handle of the app's own.
  const syncNames = useSyncNames();
  const scopeVaults = scope.kind === "vault" ? [scope.vault] : (app.vaults ?? []).map((v) => v.id);
  const me = meOver(syncNames, scopeVaults);
  const asked: AssignChoice | null = assign === "me" && me !== null ? { handle: me } : assign;
  const askedKey = JSON.stringify(asked);
  // On "Me" while the shell has not said yet who that is, the list keeps loading: the core's
  // `assign:me` would match nobody and show the list as empty.
  const awaitingMe = assign === "me" && meAwaited(syncNames, scopeVaults);
  const result = useLoad(() => (awaitingMe ? new Promise<never>(() => undefined) : core.queryTasks(scope, query, status, asked ?? undefined).then((value) => ({ ...value, start }))), [core, scopeKey, key, tasksRev, status, askedKey, awaitingMe]);
  const intl = useIntl();
  const printItems = usePrintItems();
  // What printing the list prints (R-3.6.52): its tasks as shown, under its name, vault and status.
  const vaultNames = scope.kind === "vault" ? (app.vaults?.find((v) => v.id === scope.vault)?.name ?? "") : intl.formatList((app.vaults ?? []).map((v) => v.name));
  const ready = result.status === "ready" && result.value.ok ? result.value : null;
  const reason = (e: QueryParseError | undefined) => t(e === undefined ? "query.invalid" : queryErrorMessage(e));
  const { vaults } = app;
  // A vault whose query fails is named above the other vaults' tasks (R-3.6.31), on paper too.
  const failedIn = useMemo(
    () =>
      (ready?.failed ?? []).map((f) => ({
        vault: f.vault,
        text: t("query.failedIn", { vault: vaults?.find((v) => v.id === f.vault)?.name ?? f.vault, reason: t(f.error === undefined ? "query.invalid" : queryErrorMessage(f.error)) }),
      })),
    [ready, vaults, t],
  );
  // The "Assigned to" choice narrowing the list, as its option reads and as a print names it
  // (review answer Q4, docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md):
  // a list narrowed to some of its tasks says so, on paper and when nothing matches.
  const known = useMemo(() => (people.status === "ready" ? people.value : []), [people]);
  const narrowed = useMemo(() => {
    if (assign === null) return null;
    if (assign === "none") return { option: t("tasks.assign.none"), printed: t("tasks.assign.toNone") };
    if (assign === "me") return { option: t("tasks.assign.me"), printed: t("tasks.assign.toMe") };
    const name = assigneeLabel(t, known, assign.handle);
    return { option: name, printed: t("tasks.assign.to", { name }) };
  }, [assign, known, t]);
  const print = useMemo<Printable | null>(() => {
    if (!printable || ready === null) return null;
    const rows = ready.tasks ?? [];
    const notices = failedIn.map((f) => f.text);
    const choices = [...(ready.status_fixed ? [] : [t(STATUS_LABELS[status])]), ...(narrowed === null ? [] : [narrowed.printed])];
    const content = { title: label, vault: vaultNames, ...(choices.length === 0 ? {} : { subtitle: choices.join(" · ") }), body: <TaskListPrint rows={rows} notices={notices} /> };
    return { prepare: () => Promise.resolve(content) };
  }, [printable, ready, status, label, vaultNames, t, failedIn, narrowed]);
  useRegisterPrintable(print);
  // New tasks go to the list's vault, or the one new things go to in an "All vaults" list.
  const vault = scope.kind === "vault" ? (app.vaults?.find((v) => v.id === scope.vault) ?? null) : app.vault;
  if (result.status === "loading") return <p className="section__status" role="status">{t("list.loading")}</p>;
  if (result.status === "error")
    return (
      <CoreErrorMessage error={result.error} />
    );
  const { ok, tasks = [], error, sort = [], status_fixed: fixed, defaults } = result.value;
  if (!ok)
    return (
      <p className="section__status section__status--error" role="alert">
        {t("query.failed", { reason: reason(error) })}
      </p>
    );
  // A vault whose query fails is named above the other vaults' tasks (R-3.6.31).
  const failures = failedIn.map((f) => (
    <p key={f.vault} className="section__status section__status--error" role="alert">
      {f.text}
    </p>
  ));
  // The query's own status applies when it names one (`is:done`): no toggle then (R-3.6.45).
  const shown: StatusChoice = fixed ? "all" : status;
  // A new task is open: it is added where open tasks show, not in "Done".
  const addable = shown !== "done";
  const inVault = handles.status === "ready" ? handles.value : [];
  // Shown once anyone is assigned in the vault, or while a choice narrows the list (assumed
  // 2026-11-29, not confirmed): a vault where nobody is assigned has nothing to choose.
  const assignable = inVault.length > 0 || assign !== null;
  const bar = (
    <div className="tasks__bar">
      {addable ? <AddTaskRow vault={vault} defaults={defaults} /> : <span />}
      <div className="tasks__bar-end">
        {assignable && <AssignFilter value={assign} onChange={setAssign} handles={inVault} people={known} me={me} />}
        {!fixed && <StatusToggle value={status} onChange={setStatus} />}
        {printable && (
          <RowMenu label={t("print.listMenu")} items={[...menuItems, ...printItems]} className="tasks__more" tabbable>
            <span aria-hidden="true">{GLYPHS.more}</span>
          </RowMenu>
        )}
      </div>
    </div>
  );
  if (tasks.length === 0)
    return (
      <>
        {bar}
        {failures}
        {narrowed !== null ? (
          <EmptyState title={t("tasks.emptyAssigned")} body={t("tasks.emptyAssignedBody", { choice: narrowed.option })} />
        ) : (
          <EmptyState title={t(shown === "done" ? "tasks.emptyDone" : emptyTitle)} body={t(shown === "done" ? "tasks.emptyDoneBody" : emptyBody)} />
        )}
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
        listKey={listKey}
        startKey={result.value.start}
        reorderable={fileOrder}
        reschedule={reschedule && shown === "open"}
        days={reschedule && shown === "open"}
        {...(addable ? { addTo: { vault, defaults } } : {})}
      />
    </>
  );
}
