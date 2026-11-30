// R-3.6.71: the decision handoff's Outcome (docs/proposals/agent-collaboration.md "Summary" 5).
// Completing a task that an open task waits on asks for an optional Outcome, pre-filled with the
// ticked options, with `[[` link suggestions as in the editor; the core writes it under the task
// as `Outcome: …` in the same change as the completion (R-3.1.71, R-3.10.31).
import { createContext, use, useCallback, useId, useRef, useState, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import type { Op, TaskDetail, TaskRef, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { Dialog } from "../Dialog";
import { useLinkSuggest } from "../links/useLinkSuggest";

/** What the dialog is asked about. */
export interface OutcomeRequest {
  readonly vault: VaultId;
  /** The task being completed. */
  readonly title: string;
  /** How many open tasks wait on it. */
  readonly waiting: number;
  /** The field's text at first: the task's Outcome, else its ticked options. */
  readonly prefill: string;
}

/** Complete with this Outcome (null: Skip, none written), or don't complete at all (Cancel, Escape). */
export type OutcomeChoice = { readonly kind: "complete"; readonly outcome: string | null } | { readonly kind: "cancel" };

type Ask = (request: OutcomeRequest) => Promise<OutcomeChoice>;

const Context = createContext<Ask | null>(null);

/**
 * The field's first text (R-3.6.71, assumed 2026-11-29, not confirmed): the task's Outcome when
 * it has one (completing it again edits it), else its ticked options, the titles of its done
 * direct subtasks, joined by "; ".
 */
export function outcomePrefill(detail: Pick<TaskDetail, "outcome" | "subtasks">): string {
  if (detail.outcome !== null && detail.outcome.trim() !== "") return detail.outcome;
  return detail.subtasks
    .filter((s) => s.status === "done")
    .map((s) => s.title)
    .join("; ");
}

/** The dialog: an optional one-line Outcome, Complete, Skip (complete, no Outcome) and Cancel. */
export function OutcomeDialog({ request, onDone }: { readonly request: OutcomeRequest; readonly onDone: (choice: OutcomeChoice) => void }) {
  const t = useT();
  const titleId = useId();
  const inputId = useId();
  const hintId = useId();
  // Notes and headings only: an Outcome links what was decided, not other tasks.
  const suggest = useLinkSuggest({ vault: request.vault, initial: request.prefill, tasks: false, label: t("outcome.suggestions") });
  const text = suggest.text;
  const cancel = () => {
    onDone({ kind: "cancel" });
  };
  return (
    <Dialog labelledBy={titleId} onClose={cancel} className="dialog--outcome" initialFocus=".outcome__input">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          // One line: the core refuses a line break, so none is sent (R-3.1.71).
          const outcome = text.replace(/\s+/gu, " ").trim();
          onDone({ kind: "complete", outcome: outcome === "" ? null : outcome });
        }}
      >
        <h2 id={titleId} className="dialog__title">
          {t("outcome.title")}
        </h2>
        <p className="outcome__intro">{t("outcome.intro", { count: request.waiting, title: request.title })}</p>
        <label htmlFor={inputId} className="outcome__label">
          {t("outcome.label")}
        </label>
        <input
          id={inputId}
          {...suggest.field}
          type="text"
          className="outcome__input"
          aria-describedby={hintId}
          onKeyDown={(event) => {
            suggest.onKeyDown(event);
          }}
        />
        {suggest.listbox}
        <p id={hintId} className="dialog__note">
          {t("outcome.hint")}
        </p>
        <div className="dialog__actions">
          <button type="button" className="button" onClick={cancel}>
            {t("outcome.cancel")}
          </button>
          <button
            type="button"
            className="button"
            onClick={() => {
              onDone({ kind: "complete", outcome: null });
            }}
          >
            {t("outcome.skip")}
          </button>
          <button type="submit" className="button button--primary">
            {t("outcome.complete")}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

/** Asks for Outcomes for the whole app: one dialog at a time, a new question cancelling the last. */
export function OutcomeProvider({ children }: { readonly children: ReactNode }) {
  const [pending, setPending] = useState<{ readonly request: OutcomeRequest; readonly resolve: (choice: OutcomeChoice) => void; readonly id: number } | null>(null);
  const next = useRef(0);
  const ask = useCallback<Ask>(
    (request) =>
      new Promise((resolve) => {
        next.current += 1;
        const id = next.current;
        setPending((previous) => {
          previous?.resolve({ kind: "cancel" });
          return { request, resolve, id };
        });
      }),
    [],
  );
  return (
    <Context value={ask}>
      {children}
      {pending !== null && (
        <OutcomeDialog
          key={pending.id}
          request={pending.request}
          onDone={(choice) => {
            pending.resolve(choice);
            setPending(null);
          }}
        />
      )}
    </Context>
  );
}

/** Hands the app's Outcome dialog to a separate React root (the editor's query widgets). */
export function OutcomeBridge({ ask, children }: { readonly ask: Ask | null; readonly children: ReactNode }) {
  return <Context value={ask}>{children}</Context>;
}

/** The app's Outcome dialog; null outside its provider (a completion then asks nothing). */
export function useAskOutcome(): Ask | null {
  return use(Context);
}

/**
 * The op that completes `task` (R-3.6.71): when an open task waits on it, the Outcome dialog
 * asks first, and the op carries what was written; null when the person cancelled. `blocking`
 * is the row's when the caller has one; without it (a checkbox in the editor) the core is
 * asked.
 */
export function useCompleteOp(): (task: TaskRef, blocking: boolean | null) => Promise<Op | null> {
  const core = useCore();
  const ask = useAskOutcome();
  return useCallback(
    async (task: TaskRef, blocking: boolean | null) => {
      const plain: Op = { kind: "complete", task };
      if (ask === null || blocking === false) return plain;
      // The Outcome is optional: when the details can't be read, the completion the person
      // asked for goes ahead without one (and fails on its own if the task is gone).
      const detail = await core.getTask(task).catch(() => null);
      if (detail?.task.blocking !== true) return plain;
      const choice = await ask({
        vault: task.vault,
        title: detail.task.title,
        waiting: detail.blocks.filter((b) => b.status === "open").length,
        prefill: outcomePrefill(detail),
      });
      if (choice.kind === "cancel") return null;
      return choice.outcome === null ? plain : { kind: "complete", task, outcome: choice.outcome };
    },
    [core, ask],
  );
}
