// SPDX-License-Identifier: AGPL-3.0-or-later
import { useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { CaptureDefaults, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState, useRevision } from "../AppState";
import { CaptureInput, createdProjectName, newProjectName, useCaptureState } from "../CaptureField";
import { ProjectFolderDialog } from "../notes/ProjectFolder";
import { ERROR_MESSAGES } from "../errors";
import { formatPlainDate, GLYPHS } from "../format";
import { useLoad } from "../useLoad";
import { useToast } from "../Toast";
import { useDateFormat } from "../../i18n/I18nProvider";
import { withStatus } from "./statusMenu";
import { CaptureStatusButton } from "./StatusMenu";

/** What a list's defaults give a new task, in words ("due Sat 28 Nov, project Website"). */
function DefaultsNote({ vault, defaults }: { readonly vault: VaultSummary | null; readonly defaults: CaptureDefaults }) {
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

/**
 * 06 "Add task": an inline capture field in a task list. It reads the text as quick capture does
 * (chips, `>`/`@`/`#` pickers) and saves it with the list's defaults (a typed date, priority or
 * `#Name` wins over them). Enter saves and keeps the row open for the next task; Escape closes it.
 * A new `#Name` project asks for its folder first, the vault's root selected (R-3.7.15).
 */
export function AddTaskRow({
  vault,
  defaults,
  group,
  open: startOpen = false,
  onClose,
}: {
  /** The vault the task is written to. */
  readonly vault: VaultSummary | null;
  readonly defaults: CaptureDefaults | null;
  /** The heading the row is under (Upcoming's day, By project's project), for its label. */
  readonly group?: string;
  /** Opened already (a heading's "+" was clicked). */
  readonly open?: boolean;
  readonly onClose?: () => void;
}) {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  const { bump } = useAppState();
  const [open, setOpen] = useState(startOpen);
  const [error, setError] = useState<CoreError | null>(null);
  const [saving, setSaving] = useState(false);
  /** The new project the save asks a folder for (R-3.7.15). */
  const [asking, setAsking] = useState<string | null>(null);
  const state = useCaptureState(vault);
  // R-3.6.57: the status button starts at the list's (a status group's, a `status:` view's), else none.
  const [status, setStatus] = useState<string | null>(defaults?.status ?? null);
  const sent = withStatus(defaults, status);
  const close = () => {
    setOpen(false);
    state.clear();
    setStatus(defaults?.status ?? null);
    setError(null);
    onClose?.();
  };

  if (!open)
    return (
      <button
        type="button"
        className="add-task__open"
        disabled={vault === null}
        onClick={() => {
          setOpen(true);
        }}
      >
        <span aria-hidden="true">{GLYPHS.add}</span> {group === undefined ? t("addTask.open") : t("addTask.openIn", { group })}
      </button>
    );

  const save = async (folder: string | null) => {
    setAsking(null);
    if (vault === null || state.text.trim() === "" || saving) return;
    setSaving(true);
    try {
      if (folder === null) {
        const made = newProjectName(state);
        if (made !== null) {
          setAsking(made);
          return;
        }
      }
      const result = await core.capture({
        vault: vault.id,
        text: state.text,
        ignored: state.ignored,
        locale: state.grammar,
        date_order: state.dateOrder,
        ...(sent === null ? {} : { defaults: sent }),
        ...(folder === null || folder === "" ? {} : { project_folder: folder }),
      });
      state.clear();
      setStatus(defaults?.status ?? null);
      setError(null);
      bump();
      const made = result.created_project;
      if (made !== null) toast({ text: t("addTask.projectCreated", { name: await createdProjectName(core, vault.id, made) }) });
    } catch (raw: unknown) {
      setError(toCoreError(raw));
    } finally {
      setSaving(false);
    }
  };

  const submit = (event: React.SyntheticEvent) => {
    event.preventDefault();
    void save(null);
  };

  return (
    <>
      <form className="add-task" onSubmit={submit}>
        <div className="capture__row">
          <div className="capture__main">
            <CaptureInput
              state={state}
              label={group === undefined ? t("addTask.label") : t("addTask.openIn", { group })}
              placeholder={t("capture.placeholder")}
              autoFocus
              onKeyDown={(event) => {
                // The list's keys never act on what is typed here.
                event.stopPropagation();
                if (event.key === "Escape") {
                  event.preventDefault();
                  close();
                }
              }}
            />
          </div>
          <CaptureStatusButton vault={vault?.id} value={status} onChange={setStatus} />
        </div>
        {defaults !== null && <DefaultsNote vault={vault} defaults={defaults} />}
        {error !== null && (
          <p className="dialog__note dialog__note--error" role="alert">
            {t(ERROR_MESSAGES[error.code])}
          </p>
        )}
        <div className="add-task__actions">
          <button type="button" className="button" onClick={close}>
            {t("capture.cancel")}
          </button>
          <button type="submit" className="button button--primary" disabled={vault === null || saving || state.text.trim() === ""}>
            {t("addTask.save")}
          </button>
        </div>
      </form>
      {/* Outside the row's form: the question is a form of its own. */}
      {asking !== null && vault !== null && (
        <ProjectFolderDialog
          vault={vault.id}
          name={asking}
          onPick={(folder) => void save(folder)}
          onCancel={() => {
            setAsking(null);
          }}
        />
      )}
    </>
  );
}
