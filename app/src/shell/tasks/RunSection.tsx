// SPDX-License-Identifier: AGPL-3.0-or-later
// A run on its tasks' panel (R-3.6.120; docs/proposals/procedures.md steps 4 and 5): the run's
// task and procedure, how far along it is, the decision it waits on, a notice when the
// procedure changed since it started (§Q1 (a), R-3.1.81), and "Continue the run" when a
// decision was ticked in a plain editor, so its branch is not in the run yet (R-3.1.79). The
// core says all of it (TaskDetail `run`, R-3.10.44); the panel only shows it.
import { useId } from "react";
import type { RelatedTask, TaskDetail } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useInVault } from "../AppState";
import { refOf, useTaskActions, useUndoToast, type OpenedTask } from "./useTaskActions";

export function RunSection({ detail, onOpenTask }: { readonly detail: TaskDetail; readonly onOpenTask: (task: OpenedTask) => void }) {
  const t = useT();
  const inVault = useInVault();
  const headingId = useId();
  const { apply } = useTaskActions();
  const undoToast = useUndoToast();
  const run = detail.run;
  if (run === null) return null;
  const row = detail.task;
  const opened = (task: RelatedTask): OpenedTask => ({ ref: { vault: row.vault, path: row.path, line: task.line, id: task.id }, id: task.id, title: task.title });
  const isRoot = run.task.line === row.line;
  const openButton = (task: RelatedTask) => (
    <button
      type="button"
      className="link-button"
      onClick={() => {
        onOpenTask(opened(task));
      }}
    >
      {task.title}
    </button>
  );
  return (
    <section className="detail__section run" aria-labelledby={headingId}>
      <h3 id={headingId}>{t("run.heading")}</h3>
      <dl className="fields">
        {!isRoot && (
          <>
            <dt>{t("run.task")}</dt>
            <dd>{openButton(run.task)}</dd>
          </>
        )}
        <dt>{t("run.procedure")}</dt>
        <dd>
          {run.procedure === null ? (
            <span>{t("run.missing", { name: run.named })}</span>
          ) : (
            <a href={formatHash({ section: "notes", path: run.procedure.path, ...inVault(run.procedure.vault) })}>{run.procedure.title}</a>
          )}
        </dd>
        <dt>{t("run.progressLabel")}</dt>
        <dd>
          <progress className="run__progress" max={Math.max(run.progress.total, 1)} value={run.progress.done} aria-hidden="true" />
          {t("run.progress", { done: run.progress.done, total: run.progress.total })}
        </dd>
        {run.waiting !== null && (
          <>
            <dt>{t("run.waiting")}</dt>
            <dd>{run.waiting.line === row.line ? <span>{run.waiting.title}</span> : openButton(run.waiting)}</dd>
          </>
        )}
      </dl>
      {run.changed && <p className="run__notice">{t("run.changed")}</p>}
      {run.pending.length > 0 && (
        <div className="run__notice run__notice--action" role="status">
          <p>{t("run.pending", { count: run.pending.length })}</p>
          <button
            type="button"
            className="button button--primary"
            onClick={() =>
              void apply(row, [{ kind: "continue_run", task: refOf(row) }]).then((result) => {
                if (result !== null) undoToast(row.vault, result, t("run.continued"));
              })
            }
          >
            {t("run.continue")}
          </button>
        </div>
      )}
    </section>
  );
}
