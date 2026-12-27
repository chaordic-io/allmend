// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useRef, useState } from "react";
import { useCore } from "../core/CoreProvider";
import { toCoreError, type CoreError } from "../core/errors";
import type { CaptureProject, VaultSummary } from "../core/types";
import { useT } from "../i18n/useT";
import { CaptureInput, createdProjectName, unknownProject, useCaptureState, type CaptureDraft } from "./CaptureField";
import { Dialog } from "./Dialog";
import { ERROR_MESSAGES } from "./errors";
import { answerFields, CreateProjectQuestion, type ProjectAnswer } from "./notes/ProjectFolder";
import { CaptureStatusButton } from "./tasks/StatusMenu";

export type { CaptureDraft } from "./CaptureField";

/**
 * Quick capture (06): the core reads the text as it is typed and its chips are highlighted in
 * place (./CaptureField.tsx). `>` picks a note or project, `@` an assignee and `#` a project. A
 * project that doesn't exist (a new `#Name`, a typed `@project(key)` naming none) is asked about on
 * save, "Create project “Name”?" with its name and folder, Top level selected; Create project makes
 * it and files the task there, Don't add a project saves the task without it (R-3.7.15). What is
 * saved is the core's canonical line.
 */
export function CaptureDialog({
  vault,
  onClose,
  onCaptured,
  initial,
  onDraft,
}: {
  readonly vault: VaultSummary | null;
  readonly onClose: () => void;
  /** Told what was saved (R-3.6.18): whether the task went to the Inbox, and the name of the
   * project its `#Name` made, if it made one. */
  readonly onCaptured: (saved: { readonly inbox: boolean; readonly createdProject: string | null }) => void;
  /** A draft to go on with (the dialog was replaced by the command palette meanwhile). */
  readonly initial?: CaptureDraft | undefined;
  /** Told of every change to the draft. */
  readonly onDraft?: ((draft: CaptureDraft) => void) | undefined;
}) {
  const core = useCore();
  const t = useT();
  const titleId = useId();
  const state = useCaptureState(vault, initial, onDraft);
  const [error, setError] = useState<CoreError | null>(null);
  const [saving, setSaving] = useState(false);
  /** A save is in flight: a second Enter or click on the project question saves nothing more. */
  const inFlight = useRef(false);
  /** The project that doesn't exist the save asks about (R-3.7.15); null while the capture is shown. */
  const [asking, setAsking] = useState<CaptureProject | null>(null);
  /** The status button's choice (R-3.6.57): null is none; a typed `@status(…)` wins in the core. */
  const [status, setStatus] = useState<string | null>(null);
  const { text, ignored, preview, grammar, dateOrder } = state;

  // Quick capture goes to the Inbox unless a note or project is named (`>` or `#`).
  const placed = (preview?.target ?? null) !== null || (preview?.project ?? null) !== null;

  /** Saves; `answer` is the project question's, null before it was asked. */
  const save = async (answer: { readonly to: ProjectAnswer; readonly asked: string } | null) => {
    if (vault === null || text.trim() === "" || inFlight.current) return;
    if (answer === null) {
      const unknown = unknownProject(state);
      if (unknown !== null) {
        setAsking(unknown);
        return;
      }
    }
    inFlight.current = true;
    setSaving(true);
    try {
      // Where it went is the core's answer, not the last preview, which can lag what was typed.
      const result = await core.capture({
        vault: vault.id,
        text,
        ignored,
        locale: grammar,
        date_order: dateOrder,
        ...(status === null ? {} : { defaults: { status } }),
        ...(answer === null ? {} : answerFields(answer.to, answer.asked)),
      });
      const made = result.created_project;
      onCaptured({ inbox: result.inbox, createdProject: made === null ? null : await createdProjectName(core, vault.id, made) });
      onClose();
    } catch (raw: unknown) {
      const error = toCoreError(raw);
      setSaving(false);
      inFlight.current = false;
      // A typed `@project(key)` the last preview had not read yet (it lagged the text): the core
      // refused it unanswered, so the question is asked as a current preview would have (review
      // app-ui#3).
      const refusal = error.refusal;
      if (answer === null && refusal?.kind === "unknownProject") {
        setAsking({ name: refusal.name, key: null, exists: false, token: refusal.token });
        return;
      }
      setAsking(null);
      setError(error);
    }
  };

  const submit = (event: React.SyntheticEvent) => {
    event.preventDefault();
    void save(null);
  };

  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="capture">
      {asking !== null && vault !== null ? (
        <CreateProjectQuestion
          vault={vault.id}
          name={asking.name}
          titleId={titleId}
          busy={saving}
          onAnswer={(to) => void save({ to, asked: asking.name })}
          onCancel={() => {
            setAsking(null);
          }}
        />
      ) : (
        <form onSubmit={submit}>
          <h2 id={titleId} className="dialog__title">
            {t("capture.title")}
          </h2>
          <div className="capture__row">
            <div className="capture__main">
              <CaptureInput
                state={{
                  ...state,
                  change: (next, caret) => {
                    setError(null);
                    state.change(next, caret);
                  },
                }}
                label={t("capture.label")}
                placeholder={t("capture.placeholder")}
                // Back from the project question, the text takes the focus again.
                autoFocus
              />
            </div>
            <CaptureStatusButton vault={vault?.id} value={status} onChange={setStatus} />
          </div>
          {vault === null && <p className="dialog__note">{t("capture.needsVault")}</p>}
          {vault !== null && <p className="dialog__note">{t("capture.hint")}</p>}
          {error !== null && (
            <p className="dialog__note dialog__note--error" role="alert">
              {t(ERROR_MESSAGES[error.code])}
            </p>
          )}
          <div className="dialog__actions">
            <button type="button" className="button" onClick={onClose}>
              {t("capture.cancel")}
            </button>
            <button type="submit" className="button button--primary" disabled={vault === null || saving || text.trim() === ""}>
              {t(placed ? "capture.submitTo" : "capture.submit")}
            </button>
          </div>
        </form>
      )}
    </Dialog>
  );
}
