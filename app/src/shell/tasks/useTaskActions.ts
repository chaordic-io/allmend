import { useCallback } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { ApplyResult, Op, TaskId, TaskRef, TaskRow, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { formatPlainDate } from "../format";
import { useReportError } from "../CoreErrorMessage";
import { useToast } from "../Toast";
import { useDateFormat } from "../../i18n/I18nProvider";
import { currentPick, statusOp, type StatusPick } from "./statusMenu";

export const refOf = (row: TaskRow): TaskRef => ({ vault: row.vault, path: row.path, line: row.line, id: row.id });

/** Applies ops for a task view: reports failures, refreshes, and offers undo where it applies. */
export function useTaskActions(): {
  apply: (row: TaskRow, ops: readonly Op[]) => Promise<ApplyResult | null>;
  toggle: (row: TaskRow) => Promise<void>;
} {
  const core = useCore();
  const report = useReportError();
  const { bump } = useAppState();

  const apply = useCallback(
    async (row: TaskRow, ops: readonly Op[]) => {
      try {
        const result = await core.applyOps(row.vault, ops);
        bump();
        return result;
      } catch (raw: unknown) {
        report(raw);
        return null;
      }
    },
    [core, bump, report],
  );

  const completed = useCompletionToast();
  const toggle = useCallback(
    async (row: TaskRow) => {
      const completing = row.status === "open";
      const result = await apply(row, [{ kind: completing ? "complete" : "reopen", task: refOf(row) }]);
      if (result === null || !completing) return;
      completed(row.vault, result);
    },
    [apply, completed],
  );

  return { apply, toggle };
}

/** The history changes a write made, newest last: `changes` when the call listed any, else `change`. */
export function changesOf(result: Pick<ApplyResult, "change" | "changes">): readonly string[] {
  if (result.changes.length > 0) return result.changes;
  return result.change === null ? [] : [result.change];
}

/** A toast with Undo for a write: Undo takes back every change it made, newest first (one undo). */
export function useUndoToast(): (vault: VaultId, result: Pick<ApplyResult, "change" | "changes">, text: string) => void {
  const core = useCore();
  const toast = useToast();
  const report = useReportError();
  const { bump } = useAppState();
  return useCallback(
    (vault, result, text) => {
      const changes = changesOf(result);
      if (changes.length === 0) {
        toast({ text });
        return;
      }
      const undo = async () => {
        for (const change of [...changes].reverse()) await core.undo(vault, change);
      };
      toast({
        text,
        undo: () => {
          void undo().then(bump, (raw: unknown) => {
            bump();
            report(raw);
          });
        },
      });
    },
    [core, bump, report, toast],
  );
}

/**
 * R-3.6.15: the toast after completing a task, wherever it was completed: Undo (the core's undo of
 * that change), and for a recurring task the next instance's date.
 */
export function useCompletionToast(): (vault: VaultId, result: ApplyResult) => void {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const undoToast = useUndoToast();
  return useCallback(
    (vault: VaultId, result: ApplyResult) => {
      const next = result.next?.due ?? null;
      undoToast(vault, result, next === null ? t("task.completed") : t("task.completedNext", { date: formatPlainDate(intl, next, dateFormat) }));
    },
    [undoToast, t, intl, dateFormat],
  );
}

/** The task the detail panel was opened on: its address then, and what identifies it. */
export interface OpenedTask {
  readonly ref: TaskRef;
  readonly id: TaskId | null;
  readonly title: string;
}

export const openedOf = (row: TaskRow): OpenedTask => ({ ref: refOf(row), id: row.id, title: row.title });

/** Whether `row` is the task that was opened: the same `@id`, or the same note and title. */
export const isOpened = (opened: OpenedTask, row: TaskRow) =>
  row.vault === opened.ref.vault && row.path === opened.ref.path && (opened.id === null ? row.title === opened.title : row.id === opened.id);

/**
 * R-3.6.57: what a status menu's choice does to a task
 * (docs/decisions/2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md): a
 * status sends `set_status` (which reopens a closed task), the checked choice again clears it
 * (`set_status` null, which reopens a cancelled task) with no toast, and Cancelled cancels it with
 * an Undo toast (the task leaves a To do list).
 */
export function useChooseStatus(): (row: TaskRow, pick: StatusPick) => Promise<void> {
  const t = useT();
  const { apply } = useTaskActions();
  const undoToast = useUndoToast();
  return useCallback(
    async (row: TaskRow, pick: StatusPick) => {
      const op = statusOp(pick, currentPick(row), refOf(row));
      const result = await apply(row, [op]);
      if (result === null) return;
      if (op.kind === "cancel") undoToast(row.vault, result, t("task.cancelledToast"));
    },
    [apply, undoToast, t],
  );
}
