// SPDX-License-Identifier: AGPL-3.0-or-later
import { use, useCallback } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { usePlatform } from "../../platform/PlatformProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { ApplyResult, Op, TaskId, TaskRef, TaskRow, VaultId } from "../../core/types";
import { useList, useT } from "../../i18n/useT";
import { useAppState, type VaultChange } from "../AppState";
import { formatPlainDate } from "../format";
import { useReportError } from "../CoreErrorMessage";
import { useToast } from "../Toast";
import { useDateFormat } from "../../i18n/I18nProvider";
import { currentPick, statusOp, type StatusPick } from "./statusPicks";
import { holderNames, movedUnderneath } from "./claims";
import { useCompleteOp } from "./Outcome";
import { afterPaint, OptimismContext, type Optimism } from "./optimistic";

export const refOf = (row: TaskRow): TaskRef => ({ vault: row.vault, path: row.path, line: row.line, id: row.id });

/**
 * The writes the "moved underneath" notice was shown for (R-3.6.70): the toast a caller would show
 * for one ("Task deleted.") gives way to it, as one toast is shown at a time and both undo the
 * same write.
 */
const NOTICED = new WeakSet<object>();

/**
 * Applies ops for a task view: reports failures, refreshes, and offers undo where it applies. A
 * write that went over a claim the row did not show says so, with Undo (R-3.6.70): the person's
 * write stands (last write wins), the notice only tells them.
 */
/** The ops that change lines in notes that are there, never which files there are. */
const LINES_ONLY: ReadonlySet<Op["kind"]> = new Set<Op["kind"]>([
  "complete",
  "reopen",
  "cancel",
  "set_due",
  "set_due_time",
  "set_priority",
  "set_status",
  "set_title",
  // A title edit moves its task as triage does (R-3.7.15); a project it makes sets `created`.
  "edit_title",
  "set_project",
  "clear_project",
  "set_repeat",
  "set_description",
  "claim_task",
  "release_claim",
  "add_blocker",
  "remove_blocker",
  "complete_subtasks",
  "delete_task",
  "move",
  "ensure_id",
  "update_task",
  "add_comment",
  "edit_comment",
  "delete_comment",
]);

/**
 * What a write changed, for the loads that read it (R-3.6.154): the files it wrote, and whether
 * a file came, went or moved (an op not known to change lines only, or a note it created); with
 * `vault`, the vault it was applied to (ops change their own vault only), so another vault's loads
 * stay.
 */
export function changeOf(ops: readonly Op[], result: Pick<ApplyResult, "files" | "created">, vault?: VaultId): VaultChange {
  return { ...(vault === undefined ? {} : { vault }), paths: result.files.map((f) => f.path), files: result.created !== null || ops.some((op) => !LINES_ONLY.has(op.kind)) };
}

/**
 * Applies `ops` for `row`. A failure is said as a toast, unless `handled` (given the error) says
 * it was said where it happened (a comment changed meanwhile, R-3.6.163): null either way.
 */
export type ApplyOps = (row: TaskRow, ops: readonly Op[], handled?: (error: CoreError) => boolean) => Promise<ApplyResult | null>;

export function useTaskActions(own?: Optimism | null): {
  apply: ApplyOps;
  toggle: (row: TaskRow) => Promise<void>;
} {
  // The list the row is shown in shows the write at once (./optimistic.ts): the list's own
  // (`own`, for the list's handlers) or the one around this component.
  const around = use(OptimismContext);
  const optimism = own ?? around;
  const core = useCore();
  const platform = usePlatform();
  const report = useReportError();
  const { bump } = useAppState();
  const t = useT();
  const list = useList();
  const undoToast = useUndoToast();

  const apply = useCallback<ApplyOps>(
    async (row, ops, handled) => {
      const end = optimism?.begin(row, ops);
      try {
        // The row shows the change first (R-3.6.154): where the core works on the page's thread
        // (the web build's WebAssembly), the write goes once that frame is painted, so it never
        // holds the change back; the desktop's core answers over IPC, off the page's thread.
        if (end !== undefined && end !== null && platform.kind === "web") await afterPaint();
        const result = await core.applyOps(row.vault, ops);
        end?.(true);
        bump(changeOf(ops, result, row.vault));
        const holder = movedUnderneath(row, ops, result);
        if (holder !== null) {
          const text = holder.by.length === 0 ? t("task.heldMovedSomeone") : t("task.heldMoved", { names: holderNames(t, list, holder.by, false), count: holder.by.length });
          undoToast(row.vault, result, text);
          NOTICED.add(result);
        }
        return result;
      } catch (raw: unknown) {
        // Taken back from the row: the file never changed (nothing to lose), the toast says why.
        end?.(false);
        if (handled?.(toCoreError(raw)) !== true) report(raw);
        return null;
      }
    },
    [core, bump, report, t, list, undoToast, optimism, platform],
  );

  const completed = useCompletionToast();
  const completeOp = useCompleteOp();
  const toggle = useCallback(
    async (row: TaskRow) => {
      const completing = row.status === "open";
      let op: Op | null = { kind: "reopen", task: refOf(row) };
      // Shown on the row at once (R-3.6.154) when the tick can't ask for an Outcome (nothing waits
      // on the task, it has no subtasks: R-3.6.71, R-3.6.121); the write itself shows it from then
      // on (apply). One that may ask shows once it is written, so a second click while it asks
      // still asks again rather than reopening (R-3.6.71: a double click completes once).
      const mayAsk = completing && (row.blocking || row.progress !== null);
      const early = mayAsk ? undefined : optimism?.begin(row, [completing ? { kind: "complete", task: refOf(row) } : op]);
      if (completing) {
        // A task others wait on asks for an Outcome first (R-3.6.71); Cancel completes nothing.
        try {
          // A row with subtasks may be a decision (R-3.6.121): the core says.
          op = await completeOp(refOf(row), row.progress === null ? row.blocking : null);
        } catch (raw: unknown) {
          early?.(false);
          report(raw);
          return;
        }
      }
      if (op === null) {
        early?.(false);
        return;
      }
      const result = await apply(row, [op]);
      if (result === null || !completing) return;
      completed(row.vault, result);
    },
    [apply, completed, completeOp, report, optimism],
  );

  return { apply, toggle };
}

/** The history changes a write made, newest last: `changes` when the call listed any, else `change`. */
export function changesOf(result: Pick<ApplyResult, "change" | "changes">): readonly string[] {
  if (result.changes.length > 0) return result.changes;
  return result.change === null ? [] : [result.change];
}

/**
 * A toast with Undo for a write: Undo takes back every change it made, newest first (one undo).
 * None for a write the "moved underneath" notice was shown for: that notice has the same Undo.
 * With `undone`, a toast says so once the undo is done.
 */
export function useUndoToast(): (vault: VaultId, result: Pick<ApplyResult, "change" | "changes">, text: string, undone?: string, afterUndo?: () => void) => void {
  const core = useCore();
  const toast = useToast();
  const report = useReportError();
  const { bump } = useAppState();
  return useCallback(
    (vault, result, text, undone, afterUndo) => {
      if (NOTICED.has(result)) return;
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
          void undo().then(
            () => {
              bump();
              afterUndo?.();
              if (undone !== undefined) toast({ text: undone });
            },
            (raw: unknown) => {
              bump();
              report(raw);
            },
          );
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
export function useChooseStatus(own?: Optimism | null): (row: TaskRow, pick: StatusPick) => Promise<void> {
  const t = useT();
  const { apply } = useTaskActions(own);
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
