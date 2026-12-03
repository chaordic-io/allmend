// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useRef, useState } from "react";
import { useCore } from "../core/CoreProvider";
import { toCoreError, type CoreError } from "../core/errors";
import type { VaultSummary } from "../core/types";
import { useT } from "../i18n/useT";
import { CaptureInput, createdProjectName, newProjectName, useCaptureState, type CaptureDraft } from "./CaptureField";
import { Dialog } from "./Dialog";
import { ERROR_MESSAGES } from "./errors";
import { ProjectFolderQuestion } from "./notes/ProjectFolder";
import { CaptureStatusButton } from "./tasks/StatusMenu";

export type { CaptureDraft } from "./CaptureField";

/**
 * Quick capture (06): the core reads the text as it is typed and its chips are highlighted in
 * place (./CaptureField.tsx). `>` picks a note or project, `@` an assignee and `#` a project, an
 * unknown one made on save in the folder asked for then, the vault's root selected (R-3.7.15).
 * What is saved is the core's canonical line.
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
  /** A save is in flight: a second Enter or click on the folder question saves nothing more. */
  const inFlight = useRef(false);
  /** The new project the save asks a folder for (R-3.7.15); null while the capture is shown. */
  const [asking, setAsking] = useState<string | null>(null);
  /** The status button's choice (R-3.6.57): null is none; a typed `@status(…)` wins in the core. */
  const [status, setStatus] = useState<string | null>(null);
  const { text, ignored, preview, grammar, dateOrder } = state;

  // Quick capture goes to the Inbox unless a note or project is named (`>` or `#`).
  const placed = (preview?.target ?? null) !== null || (preview?.project ?? null) !== null;

  const save = async (folder: string | null) => {
    if (vault === null || text.trim() === "" || inFlight.current) return;
    if (folder === null) {
      const made = newProjectName(state);
      if (made !== null) {
        setAsking(made);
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
        ...(folder === null || folder === "" ? {} : { project_folder: folder }),
      });
      const made = result.created_project;
      onCaptured({ inbox: result.inbox, createdProject: made === null ? null : await createdProjectName(core, vault.id, made) });
      onClose();
    } catch (raw: unknown) {
      setAsking(null);
      setError(toCoreError(raw));
      setSaving(false);
      inFlight.current = false;
    }
  };

  const submit = (event: React.SyntheticEvent) => {
    event.preventDefault();
    void save(null);
  };

  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="capture">
      {asking !== null && vault !== null ? (
        <ProjectFolderQuestion
          vault={vault.id}
          name={asking}
          titleId={titleId}
          busy={saving}
          onPick={(folder) => void save(folder)}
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
                // Back from the new project's folder question, the text takes the focus again.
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
