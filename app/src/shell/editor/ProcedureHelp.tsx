// SPDX-License-Identifier: AGPL-3.0-or-later
// What the side panel of a procedure note shows first (R-3.6.165; docs/proposals/procedure-guidance.md
// §3.3, idea 3): its problems from the live text, then "Writing a procedure", a cheat sheet of the
// parts of a procedure with an example each, then "Type / for Decision, Section and Input." and
// "Start procedure…". The sheet is open
// until hidden; hidden, it stays closed on every procedure on this device until "?" reopens it.
// The problems are never hidden. The core checks the text (`procedureCheck`, R-3.10.52), after each
// parse the editor makes, one check at a time; the app reads no procedure itself (R-3.6.117).
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, ProcedureCheck, ProcedureProblem, ProcedureProblemCode } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { remembered } from "../../platform/deviceSettings";
import { GLYPHS } from "../format";

/** Whether "Writing a procedure" is open on this device (R-3.6.165): open until hidden. */
const helpOpen = remembered<boolean>(
  "procedureHelpOpen",
  true,
  (stored) => stored !== "false",
  (open) => String(open),
);

/** The cheat sheet's open state on this device and its setter. */
export const useProcedureHelpOpen: () => [boolean, (open: boolean) => void] = helpOpen.use;

/** The message of each per-note code (R-3.1.80), naming the section or input. */
const PROBLEM_MESSAGE = {
  "procedure-missing-section": "procedure.problemMissingSection",
  "procedure-unknown-input": "procedure.problemUnknownInput",
  "procedure-invalid-inputs": "procedure.problemInvalidInputs",
} as const satisfies Record<ProcedureProblemCode, MessageKey>;

/**
 * The core's check of the text the editor holds (R-3.10.52), asked for with `request(text)` after
 * each parse: one check at a time, and while one runs only the latest text waits, so a burst of
 * typing asks once more, not once per key. Null for a note that is no procedure. A failure keeps
 * the last answer and is reported.
 */
export function useProcedureCheck(path: NotePath, report: (raw: unknown) => void): { readonly check: ProcedureCheck | null; readonly request: (text: string) => void } {
  const core = useCore();
  // Each answer with the note it is of, so a note opened in this editor never shows another's.
  const [answer, setAnswer] = useState<{ readonly path: NotePath; readonly check: ProcedureCheck | null } | null>(null);
  // What is shown, as JSON: an answer the same as it (a plain note's null, parse after parse) changes nothing.
  const shown = useRef("null");
  const queue = useRef<{ running: boolean; next: { readonly path: NotePath; readonly text: string } | null }>({ running: false, next: null });
  const reportRef = useRef(report);
  useEffect(() => {
    reportRef.current = report;
  }, [report]);
  const request = useCallback(
    (text: string) => {
      const q = queue.current;
      q.next = { path, text };
      if (q.running) return;
      q.running = true;
      void (async () => {
        while (q.next !== null) {
          const asked = q.next;
          q.next = null;
          try {
            const next = { path: asked.path, check: await core.procedureCheck(asked.path, asked.text) };
            const key = JSON.stringify(next.check === null ? null : next);
            if (key !== shown.current) {
              shown.current = key;
              setAnswer(next);
            }
          } catch (raw: unknown) {
            reportRef.current(raw);
          }
        }
        q.running = false;
      })();
    },
    [core, path],
  );
  return { check: answer?.path === path ? answer.check : null, request };
}

/** One part of a procedure in the cheat sheet: its name, its example as written, what it does. */
function Part({ name, example, text }: { readonly name: string; readonly example: readonly string[]; readonly text: string }) {
  return (
    <>
      <dt className="procedure-help__part">{name}</dt>
      <dd className="procedure-help__about">
        <code className="procedure-help__example">{example.join("\n")}</code>
        <span>{text}</span>
      </dd>
    </>
  );
}

/** The problems of the procedure (R-3.6.165), each its message and line; a click or Enter puts the cursor on the line. */
function Problems({ problems, onGoToLine }: { readonly problems: readonly ProcedureProblem[]; readonly onGoToLine: (line: number) => void }) {
  const t = useT();
  const titleId = useId();
  if (problems.length === 0) return null;
  return (
    <section className="procedure-problems" aria-labelledby={titleId}>
      <h2 id={titleId} className="note__side-title">
        {t("procedure.problemsTitle")}
      </h2>
      <ul className="procedure-problems__list">
        {problems.map((p, i) => (
          <li key={`${String(p.line)}:${p.code}:${String(i)}`}>
            <button
              type="button"
              className={`procedure-problems__item procedure-problems__item--${p.severity}`}
              onClick={() => {
                onGoToLine(p.line);
              }}
            >
              <span className="procedure-problems__line">{t("procedure.problemLine", { line: p.line })}</span>
              <span>{t(PROBLEM_MESSAGE[p.code], { name: p.name ?? "" })}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

/**
 * The side panel's first block on a procedure note (R-3.6.165): nothing for a note that is no
 * procedure. `onStart` is "Start procedure…" (null while the core doesn't list the note as one yet:
 * the button is left out); `onGoToLine` moves the cursor to a line, as the Outline does.
 */
export function ProcedureHelp({
  check,
  onStart,
  onGoToLine,
}: {
  readonly check: ProcedureCheck | null;
  readonly onStart: (() => void) | null;
  readonly onGoToLine: (line: number) => void;
}) {
  const t = useT();
  const [open, setOpen] = useProcedureHelpOpen();
  const titleId = useId();
  const sheetId = useId();
  const hide = useRef<HTMLButtonElement>(null);
  const show = useRef<HTMLButtonElement>(null);
  // After Hide or "?", focus goes to the button that took its place (only after a press: `moved`).
  const moved = useRef(false);
  useEffect(() => {
    if (!moved.current) return;
    moved.current = false;
    (open ? hide : show).current?.focus();
  }, [open]);
  if (check === null) return null;
  const toggle = (next: boolean) => {
    moved.current = true;
    setOpen(next);
  };
  const input = t("procedure.helpInputExample");
  const section = t("procedure.helpSectionExample");
  const count = check.problems.length;
  return (
    <div className="procedure-side">
      {/* Said politely when problems come or go (R-3.6.165); empty while there are none. */}
      <p className="visually-hidden" role="status">
        {count === 0 ? "" : t("procedure.problemsCount", { count })}
      </p>
      <Problems problems={check.problems} onGoToLine={onGoToLine} />
      {open ? (
        <section className="procedure-help" aria-labelledby={titleId}>
          <div className="procedure-help__header">
            <h2 id={titleId} className="note__side-title">
              {t("procedure.helpTitle")}
            </h2>
            <button
              ref={hide}
              type="button"
              className="button button--small"
              aria-expanded={true}
              aria-controls={sheetId}
              onClick={() => {
                toggle(false);
              }}
            >
              {t("procedure.helpHide")}
            </button>
          </div>
          <div id={sheetId}>
            <dl className="procedure-help__parts">
              <Part name={t("procedure.helpStep")} example={[`- [ ] ${t("procedure.helpStepExample")}`]} text={t("procedure.helpStepText")} />
              <Part
                name={t("procedure.helpDecision")}
                example={[`- [ ] ${t("procedure.helpDecisionExample")}`, `  - [ ] ${t("procedure.helpOptionExample")} → [[#${section}]]`]}
                text={t("procedure.helpDecisionText")}
              />
              <Part name={t("procedure.helpSection")} example={[`## ${section}`]} text={t("procedure.helpSectionText")} />
              <Part name={t("procedure.helpInput")} example={[`inputs: [${input}]`, `{{${input}}}`]} text={t("procedure.helpInputText")} />
              <Part name={t("procedure.helpDate")} example={["@due(+3d)"]} text={t("procedure.helpDateText")} />
            </dl>
            {/* The "/" menu's procedure items, by the names it gives them (R-3.6.99, R-3.10.53). */}
            <p className="procedure-help__slash">{t("procedure.helpSlash")}</p>
            {onStart !== null && (
              <button type="button" className="button" onClick={onStart}>
                {t("procedure.start")}
              </button>
            )}
          </div>
        </section>
      ) : (
        <button
          ref={show}
          type="button"
          className="button button--small procedure-help__show"
          aria-label={t("procedure.helpShow")}
          title={t("procedure.helpShow")}
          aria-expanded={false}
          onClick={() => {
            toggle(true);
          }}
        >
          {GLYPHS.help}
        </button>
      )}
    </div>
  );
}
