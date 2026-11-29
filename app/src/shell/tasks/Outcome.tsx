// R-3.6.71: the decision handoff's Outcome (docs/proposals/agent-collaboration.md "Summary" 5).
// Completing a task that an open task waits on asks for an optional Outcome, pre-filled with the
// ticked options, with `[[` link suggestions as in the editor; the core writes it under the task
// as `Outcome: …` in the same change as the completion (R-3.1.71, R-3.10.31).
import { createContext, use, useCallback, useId, useRef, useState, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import type { Op, SearchHit, TaskDetail, TaskRef, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { arrowStep } from "../commands";
import { Dialog } from "../Dialog";
import { linkContext } from "../linkContext";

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

/** How many `[[` suggestions the field offers at once, as the capture pickers do. */
export const OUTCOME_SUGGESTIONS = 8;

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

/** The text with the `[[` being typed before `caret` completed as `[[insert]]`, and the caret after it. */
export function insertLink(text: string, caret: number, insert: string): { text: string; caret: number } | null {
  const found = linkContext(text.slice(0, caret));
  if (found === null) return null;
  const rest = text.slice(caret);
  // A `]]` typed already right after the caret is the link's own.
  const tail = rest.startsWith("]]") ? rest.slice(2) : rest;
  const before = `${text.slice(0, found.offset)}${insert}]]`;
  return { text: `${before}${tail}`, caret: before.length };
}

/** The dialog: an optional one-line Outcome, Complete, Skip (complete, no Outcome) and Cancel. */
export function OutcomeDialog({ request, onDone }: { readonly request: OutcomeRequest; readonly onDone: (choice: OutcomeChoice) => void }) {
  const t = useT();
  const core = useCore();
  const titleId = useId();
  const inputId = useId();
  const hintId = useId();
  const listId = useId();
  const input = useRef<HTMLInputElement>(null);
  const [text, setText] = useState(request.prefill);
  const [caret, setCaret] = useState(request.prefill.length);
  const [hits, setHits] = useState<{ readonly query: string; readonly list: readonly SearchHit[] }>({ query: "", list: [] });
  const [active, setActive] = useState(0);
  const asked = useRef(0);
  const link = linkContext(text.slice(0, caret));
  // Only the answer for the `[[` being typed now is offered.
  const shown = link !== null && !link.tasks && hits.query === link.query ? hits.list : [];
  const selected = Math.min(active, Math.max(shown.length - 1, 0));
  const optionId = (i: number) => `${listId}-${String(i)}`;

  const edit = (next: string, at: number) => {
    setText(next);
    setCaret(at);
    setActive(0);
    const found = linkContext(next.slice(0, at));
    if (found === null || found.tasks) return;
    asked.current += 1;
    const id = asked.current;
    // Links resolve in the task's vault only (R-3.2.22), so only its notes are offered.
    core.suggest({ kind: "vault", vault: request.vault }, found.query, ["notes", "headings"]).then(
      (list) => {
        if (id === asked.current) setHits({ query: found.query, list: list.slice(0, OUTCOME_SUGGESTIONS) });
      },
      () => {
        // Without suggestions the link is typed by hand; it is still written as typed.
        if (id === asked.current) setHits({ query: found.query, list: [] });
      },
    );
  };
  const pick = (hit: SearchHit | undefined) => {
    if (hit === undefined) return;
    const next = insertLink(text, caret, hit.insert);
    if (next === null) return;
    edit(next.text, next.caret);
    requestAnimationFrame(() => {
      input.current?.setSelectionRange(next.caret, next.caret);
    });
  };
  const cancel = () => {
    onDone({ kind: "cancel" });
  };
  const open = shown.length > 0;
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
          ref={input}
          type="text"
          className="outcome__input"
          autoComplete="off"
          role="combobox"
          aria-expanded={open}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-describedby={hintId}
          aria-activedescendant={open ? optionId(selected) : undefined}
          value={text}
          onChange={(event) => {
            edit(event.target.value, event.target.selectionStart ?? event.target.value.length);
          }}
          onSelect={(event) => {
            setCaret(event.currentTarget.selectionStart ?? 0);
          }}
          onKeyDown={(event) => {
            if (!open) return;
            const next = arrowStep(event.key, selected, shown.length);
            if (next !== null) {
              event.preventDefault();
              setActive(next);
            } else if (event.key === "Enter" || event.key === "Tab") {
              event.preventDefault();
              pick(shown[selected]);
            } else if (event.key === "Escape") {
              // Closes the suggestions, not the dialog.
              event.preventDefault();
              event.stopPropagation();
              setHits({ query: "", list: [] });
            }
          }}
        />
        <ul id={listId} role="listbox" aria-label={t("outcome.suggestions")} className="outcome__list" hidden={!open}>
          {shown.map((hit, i) => (
            <li
              key={`${hit.kind}:${hit.path}:${hit.insert}`}
              id={optionId(i)}
              role="option"
              aria-selected={i === selected}
              className="outcome__option"
              onMouseDown={(event) => {
                // The field keeps focus; the click picks the note.
                event.preventDefault();
                pick(hit);
              }}
            >
              <span className="outcome__option-title">{hit.label}</span>
              <span className="outcome__option-path">{hit.path}</span>
            </li>
          ))}
        </ul>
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
