// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.71: the decision handoff's Outcome (docs/proposals/agent-collaboration.md "Summary" 5).
// Completing a task that an open task waits on asks for an optional Outcome, pre-filled with the
// ticked options, with `[[` link suggestions as in the editor; the core writes it under the task
// as `Outcome: …` in the same change as the completion (R-3.1.71, R-3.10.31). A decision (a task
// whose options point at sections, R-3.1.77) asks which option was chosen too: the core ticks it,
// cancels the other options and a run goes on with its branch, in the same change (R-3.6.121,
// R-3.1.79).
import { createContext, use, useCallback, useId, useRef, useState, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import type { DecisionOption, Op, TaskDetail, TaskRef, VaultId } from "../../core/types";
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
  /** A decision's options (R-3.6.121): one must be chosen; empty for any other task. */
  readonly options: readonly DecisionOption[];
}

/**
 * Complete with this Outcome (null: Skip, none written) and, for a decision, the option chosen
 * (its number); or don't complete at all (Cancel, Escape).
 */
export type OutcomeChoice = { readonly kind: "complete"; readonly outcome: string | null; readonly option: number | null } | { readonly kind: "cancel" };

type Ask = (request: OutcomeRequest) => Promise<OutcomeChoice>;

const Context = createContext<Ask | null>(null);

/**
 * The field's first text (R-3.6.71, assumed 2026-11-29, not confirmed): the task's Outcome when
 * it has one (completing it again edits it), else its ticked options, the titles of its done
 * direct subtasks, joined by "; ".
 */
export function outcomePrefill(detail: Pick<TaskDetail, "outcome" | "subtasks" | "options">): string {
  if (detail.outcome !== null && detail.outcome.trim() !== "") return detail.outcome;
  // A decision's options are chosen in the dialog itself, not written into its Outcome (R-3.6.121).
  if (detail.options.length > 0) return "";
  return detail.subtasks
    .filter((s) => s.status === "done")
    .map((s) => s.title)
    .join("; ");
}

/** The option chosen at first (R-3.6.121): the one ticked already when exactly one is, else none. */
export function initialOption(options: readonly DecisionOption[]): number | null {
  const ticked = options.filter((o) => o.ticked);
  return ticked.length === 1 && ticked[0] !== undefined ? ticked[0].number : null;
}

/**
 * The dialog: an optional one-line Outcome, Complete, Skip (complete, no Outcome) and Cancel; for
 * a decision, its options as radio buttons first, one of which must be chosen (R-3.6.121).
 */
export function OutcomeDialog({ request, onDone }: { readonly request: OutcomeRequest; readonly onDone: (choice: OutcomeChoice) => void }) {
  const t = useT();
  const titleId = useId();
  const inputId = useId();
  const hintId = useId();
  const choiceId = useId();
  const [option, setOption] = useState<number | null>(() => initialOption(request.options));
  const [missing, setMissing] = useState(false);
  const choices = useRef<HTMLFieldSetElement>(null);
  const deciding = request.options.length > 0;
  /** Completes, once an option is chosen where one must be; else says so and moves there. */
  const complete = (outcome: string | null) => {
    if (deciding && option === null) {
      setMissing(true);
      choices.current?.querySelector<HTMLInputElement>("input")?.focus();
      return;
    }
    onDone({ kind: "complete", outcome, option });
  };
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
          complete(outcome === "" ? null : outcome);
        }}
      >
        <h2 id={titleId} className="dialog__title">
          {t("outcome.title")}
        </h2>
        <p className="outcome__intro">{deciding ? t("outcome.decisionIntro", { title: request.title }) : t("outcome.intro", { count: request.waiting, title: request.title })}</p>
        {deciding && (
          <fieldset ref={choices} className="outcome__choices" aria-invalid={missing ? true : undefined} aria-describedby={missing ? `${choiceId}-error` : undefined}>
            <legend>{t("outcome.options")}</legend>
            {request.options.map((o) => (
              <label key={o.number} className="outcome__choice">
                <input
                  type="radio"
                  name={choiceId}
                  value={o.number}
                  checked={option === o.number}
                  onChange={() => {
                    setOption(o.number);
                    setMissing(false);
                  }}
                />
                <span>
                  {o.label}
                  {o.section !== null && (
                    <>
                      {" "}
                      <span className="outcome__choice-section">{t("outcome.optionSection", { section: o.section })}</span>
                    </>
                  )}
                </span>
              </label>
            ))}
            {missing && (
              <p id={`${choiceId}-error`} className="procedure__error" role="alert">
                {t("outcome.chooseOption")}
              </p>
            )}
          </fieldset>
        )}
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
              complete(null);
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
 * The op that completes `task` (R-3.6.71): when an open task waits on it, or it is a decision
 * (R-3.6.121), the Outcome dialog asks first, and the op carries what was written and the option
 * chosen; null when the person cancelled. `blocking` false says neither can be (a row with no
 * subtasks that nothing waits on); null (a checkbox in the editor) asks the core.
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
      if (detail === null) return plain;
      // A decision asks which option was chosen, whether or not anything waits on it (R-3.6.121).
      if (!detail.task.blocking && detail.options.length === 0) return plain;
      const choice = await ask({
        vault: task.vault,
        title: detail.task.title,
        waiting: detail.blocks.filter((b) => b.open).length,
        prefill: outcomePrefill(detail),
        options: detail.options,
      });
      if (choice.kind === "cancel") return null;
      return {
        kind: "complete",
        task,
        ...(choice.outcome === null ? {} : { outcome: choice.outcome }),
        ...(choice.option === null ? {} : { option: String(choice.option) }),
      };
    },
    [core, ask],
  );
}
