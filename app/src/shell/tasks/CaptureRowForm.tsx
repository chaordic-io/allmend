// SPDX-License-Identifier: AGPL-3.0-or-later
import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { CaptureDefaults, CaptureRequest, CaptureResult, VaultSummary } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { useAppState, useRevision } from "../AppState";
import { CaptureInput, useCaptureState, type CaptureState } from "../CaptureField";
import { ERROR_MESSAGES } from "../errors";
import { formatPlainDate } from "../format";
import { useLoad } from "../useLoad";
import { withStatus } from "./statusPicks";
import { CaptureStatusButton } from "./StatusMenu";
import { DescriptionBox } from "./DescriptionBox";
import { descriptionLines } from "./description";

/** What a list's defaults give a new task, in words ("due Sat 28 Nov, project Website"). */
export function DefaultsNote({ vault, defaults }: { readonly vault: VaultSummary | null; readonly defaults: CaptureDefaults }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const core = useCore();
  const key = defaults.project;
  const projectsRev = useRevision("projects");
  const projects = useLoad(
    () => (key === undefined || vault === null ? Promise.resolve([]) : core.listProjects({ kind: "vault", vault: vault.id })),
    [core, vault, key, projectsRev],
  );
  const title = projects.status === "ready" ? (projects.value.find((p) => p.key === key)?.title ?? key) : key;
  const parts = [
    ...(defaults.due === undefined ? [] : [t("addTask.due", { date: formatPlainDate(intl, defaults.due, dateFormat) })]),
    ...(title === undefined ? [] : [t("addTask.project", { name: title })]),
    ...(defaults.tag === undefined ? [] : [t("addTask.tag", { tag: defaults.tag })]),
    // R-3.6.59: the level by name. The status is on the field's own button (R-3.6.57).
    ...(defaults.priority === undefined ? [] : [t("addTask.priority", { p: defaults.priority })]),
  ];
  if (parts.length === 0) return null;
  return <p className="add-task__gets">{t("addTask.gets", { fields: intl.formatList(parts, { type: "conjunction" }) })}</p>;
}

/** An inline capture row's state and save ("Add task", "Add subtask"): {@link useCaptureRow}. */
export interface CaptureRow {
  readonly vault: VaultSummary | null;
  readonly defaults: CaptureDefaults | null;
  readonly state: CaptureState;
  /** The status button's choice (R-3.6.57), starting at the list's. */
  readonly status: string | null;
  readonly setStatus: (status: string | null) => void;
  /** The description box's text (R-3.6.167), sent with the capture as its lines. */
  readonly description: string;
  readonly setDescription: (text: string) => void;
  /** Changes when the row is emptied, so the description box starts empty again. */
  readonly descriptionKey: number;
  readonly error: CoreError | null;
  readonly saving: boolean;
  /** Whether there is something to save, and nothing being saved. */
  readonly ready: boolean;
  /** The text, status and error back to how the row opened. */
  readonly reset: () => void;
  /**
   * Saves what is typed with the list's defaults and `extra` (a parent, a project's folder). On
   * success the row is emptied for the next one, the lists reload and `after` runs; a failure
   * (of the save or of `after`) is shown on the row, its text kept.
   */
  readonly send: (extra: Pick<CaptureRequest, "parent" | "project_folder">, after?: (result: CaptureResult) => Promise<void> | void) => Promise<void>;
}

export function useCaptureRow(vault: VaultSummary | null, defaults: CaptureDefaults | null, options?: { readonly placement?: boolean }): CaptureRow {
  const core = useCore();
  const { bump } = useAppState();
  const [error, setError] = useState<CoreError | null>(null);
  const [saving, setSaving] = useState(false);
  const state = useCaptureState(vault, undefined, undefined, options);
  // R-3.6.57: the status button starts at the list's (a status group's, a `status:` view's), else none.
  const [status, setStatus] = useState<string | null>(defaults?.status ?? null);
  const [description, setDescriptionText] = useState("");
  const [descriptionKey, setDescriptionKey] = useState(0);
  const setDescription = useCallback((text: string) => {
    setDescriptionText(text);
  }, []);
  const ready = vault !== null && !saving && state.text.trim() !== "";
  const reset = () => {
    state.clear();
    setStatus(defaults?.status ?? null);
    setDescriptionText("");
    setDescriptionKey((k) => k + 1);
    setError(null);
  };
  const send: CaptureRow["send"] = async (extra, after) => {
    if (vault === null || !ready) return;
    const sent = withStatus(defaults, status);
    const lines = descriptionLines(description);
    setSaving(true);
    try {
      const result = await core.capture({
        vault: vault.id,
        text: state.text,
        ignored: state.ignored,
        locale: state.grammar,
        date_order: state.dateOrder,
        ...(sent === null ? {} : { defaults: sent }),
        ...(lines.length === 0 ? {} : { description: lines }),
        ...extra,
      });
      reset();
      bump();
      await after?.(result);
    } catch (raw: unknown) {
      setError(toCoreError(raw));
    } finally {
      setSaving(false);
    }
  };
  return { vault, defaults, state, status, setStatus, description, setDescription, descriptionKey, error, saving, ready, reset, send };
}

/**
 * The form of an inline capture row: the field, its status button, what the list's defaults give,
 * the error, and Cancel and Add. The list's keys never act from anywhere in it (R-3.6.158), its
 * buttons included: a key pressed here stays here.
 */
export function CaptureRowForm({
  row,
  label,
  className,
  onSubmit,
  onCancel,
  onFieldKey,
  note,
}: {
  readonly row: CaptureRow;
  readonly label: string;
  readonly className?: string;
  /** Why the row adds nothing now (its text is kept): said above the buttons, which then add nothing. */
  readonly note?: string | undefined;
  readonly onSubmit: () => void;
  readonly onCancel: () => void;
  /** A key in the field, before the list could see it (Escape closes the row). */
  readonly onFieldKey: (event: KeyboardEvent<HTMLInputElement>) => void;
}) {
  const t = useT();
  const form = useRef<HTMLFormElement>(null);
  const missingId = useId();
  // A task needs a title (product owner, 2026-12-11): saving with a description but no title
  // marks the title instead, until something is typed in it (R-3.6.167).
  const [asked, setAsked] = useState(false);
  const titleEmpty = row.state.text.trim() === "";
  const described = row.description.trim() !== "";
  // Typing a title or emptying the description ends the attempt: undoing either marks nothing
  // until the next save.
  if (asked && (!titleEmpty || !described)) setAsked(false);
  // Only while a description is there to keep, as the message says.
  const missing = asked && titleEmpty && described;
  const focusTitle = () => form.current?.querySelector<HTMLInputElement>("input")?.focus();
  const attempt = () => {
    if (titleEmpty && described) {
      setAsked(true);
      focusTitle();
      return;
    }
    setAsked(false);
    onSubmit();
  };
  // Saved from the description box (R-3.6.167): the emptied box is drawn anew and focus would be
  // lost; it goes back to the title for the next task, as after Enter there.
  const firstKey = useRef(row.descriptionKey);
  useEffect(() => {
    if (row.descriptionKey === firstKey.current) return;
    const active = document.activeElement;
    if (active === null || active === document.body) form.current?.querySelector<HTMLInputElement>("input")?.focus();
  }, [row.descriptionKey]);
  return (
    <form
      ref={form}
      className={className === undefined ? "add-task" : `add-task ${className}`}
      onSubmit={(event) => {
        event.preventDefault();
        attempt();
      }}
    >
      <div className="capture__row">
        <div className="capture__main">
          <CaptureInput state={row.state} label={label} placeholder={t("capture.placeholder")} autoFocus invalid={missing ? missingId : undefined}
            onKeyDown={(event) => {
              onFieldKey(event);
              // Nothing else acts on what is typed here. The row's buttons let keys through to the
              // window (F6, the app's shortcuts); the list skips keys from inside the row itself.
              event.stopPropagation();
            }}
          />
          {/* Right under the title, so Tab goes from one to the other (R-3.6.167). */}
          {row.vault !== null && (
            <DescriptionBox key={row.descriptionKey} vault={row.vault.id} initial="" onText={row.setDescription} onSave={attempt} onEscape={onCancel} />
          )}
        </div>
        <CaptureStatusButton vault={row.vault?.id} value={row.status} onChange={row.setStatus} />
      </div>
      {row.defaults !== null && <DefaultsNote vault={row.vault} defaults={row.defaults} />}
      {missing && (
        <p id={missingId} className="dialog__note dialog__note--error" role="alert">
          {t("addTask.titleMissing")}
        </p>
      )}
      {row.error !== null && (
        <p className="dialog__note dialog__note--error" role="alert">
          {t(ERROR_MESSAGES[row.error.code])}
        </p>
      )}
      {note !== undefined && (
        <p className="dialog__note dialog__note--error" role="alert">
          {note}
        </p>
      )}
      <div className="add-task__actions">
        <button type="button" className="button" onClick={onCancel}>
          {t("capture.cancel")}
        </button>
        <button type="submit" className="button button--primary" disabled={row.saving || row.vault === null || (titleEmpty && !described) || note !== undefined}>
          {t("addTask.save")}
        </button>
      </div>
    </form>
  );
}
