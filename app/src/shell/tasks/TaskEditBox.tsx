// SPDX-License-Identifier: AGPL-3.0-or-later
// A task edited in place (R-3.6.14, R-3.6.167; decision
// 2026-12-13-editing-a-task-in-a-list-opens-the-same-box-as-adding-one-fi): the box adding a task
// shows, filled in. The title as written (link suggestions and Mod+K, R-3.6.98), the description
// (loaded from the task first, so an empty box never replaces it), "Attach", the status button for
// an open task, Cancel and Save. Focus leaving the box changes nothing: it stays until saved or
// cancelled, so nothing typed is lost and nothing half-typed is written.
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { TaskRow } from "../../core/types";
import { useList, useT } from "../../i18n/useT";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { errorReason } from "../errors";
import { DescriptionBox } from "./DescriptionBox";
import { descriptionLines } from "./description";
import { CaptureStatusButton } from "./StatusMenu";
import { TaskBoxExtras } from "./TaskBox";
import { anyPicked, NOTHING_PICKED, type Picked } from "./taskFiles";
import { TitleInput } from "./TitleInput";
import { refOf } from "./useTaskActions";

/** What a save asks to write: each part only when it changed (null: unchanged). */
export interface TaskEdit {
  /** The new title, as typed. */
  readonly title: string | null;
  /** The description's lines (`set_description`). */
  readonly description: readonly string[] | null;
  /** The status (`set_status`): a name, or none. */
  readonly status: { readonly name: string | null } | null;
  /** Files, notes and a new note to attach (R-3.6.39). */
  readonly picked: Picked;
}

/** Whether a save would write nothing. */
export function editIsEmpty(edit: TaskEdit): boolean {
  return edit.title === null && edit.description === null && edit.status === null && !anyPicked(edit.picked);
}

/** The task's description as the box opens with it: none to load, loading, loaded, or not loadable. */
type Prose = { readonly kind: "none" } | { readonly kind: "loading" } | { readonly kind: "ready"; readonly lines: readonly string[] } | { readonly kind: "failed"; readonly error: CoreError };

export function TaskEditBox({
  row,
  onSave,
  onCancel,
  onDirty,
}: {
  readonly row: TaskRow;
  /** Writes the edit; resolves to whether it was written (a failure keeps the box and its contents). */
  readonly onSave: (edit: TaskEdit) => Promise<boolean>;
  readonly onCancel: () => void;
  /** Whether the box holds anything a cancel would discard. */
  readonly onDirty?: ((dirty: boolean) => void) | undefined;
}) {
  const t = useT();
  const core = useCore();
  const keyboard = useKeyboardPlatform();
  const missingId = useId();
  const form = useRef<HTMLFormElement>(null);
  // The title and status as the box opened with them: a save writes only what the user changed
  // here, never an older value over a rename or status another device or agent wrote meanwhile
  // (never lose an edit), though the row reloads while the box stays open.
  const [opened] = useState(() => ({ title: row.title, status: row.status_name }));
  const [title, setTitleText] = useState(row.title);
  const setTitle = useCallback((text: string) => {
    setTitleText(text);
  }, []);
  const [prose, setProse] = useState<Prose>(row.description.length > 0 ? { kind: "loading" } : { kind: "none" });
  const [describing, setDescribing] = useState(false);
  const [description, setDescriptionText] = useState("");
  const setDescription = useCallback((text: string) => {
    setDescriptionText(text);
  }, []);
  const open = row.status === "open";
  const [status, setStatus] = useState<string | null>(row.status_name);
  const [picked, setPicked] = useState<Picked>(NOTHING_PICKED);
  const [asked, setAsked] = useState(false);
  const [saving, setSaving] = useState(false);

  // The description is the task's prose (R-3.1.61), read from the task, not the row's preview.
  const hasProse = row.description.length > 0;
  useEffect(() => {
    if (!hasProse) return;
    let live = true;
    core.getTask(refOf(row)).then(
      (detail) => {
        if (!live) return;
        setProse({ kind: "ready", lines: detail.description });
        setDescribing(detail.description.length > 0);
      },
      (raw: unknown) => {
        if (live) setProse({ kind: "failed", error: toCoreError(raw) });
      },
    );
    return () => {
      live = false;
    };
    // The task the box opened for; a reload of the row does not load it again.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- loaded once, when the box opens
  }, []);

  const initialLines = prose.kind === "ready" ? prose.lines : [];
  const lines = descriptionLines(description);
  const edit: TaskEdit = {
    title: title === opened.title ? null : title,
    // Only a description that was loaded (or there was none to load) is ever written.
    description: describing && (prose.kind === "ready" || prose.kind === "none") && lines.join("\n") !== initialLines.join("\n") ? lines : null,
    status: open && status !== opened.status ? { name: status } : null,
    picked,
  };
  const empty = editIsEmpty(edit);
  useEffect(() => {
    onDirty?.(!empty);
  }, [empty, onDirty]);
  useEffect(
    () => () => {
      onDirty?.(false);
    },
    [onDirty],
  );

  // A write already asked for can't be called back: Cancel and Escape wait until it is done.
  const cancel = () => {
    if (!saving) onCancel();
  };
  const titleEmpty = title.trim() === "";
  // Typing a title ends the attempt: the mark goes until the next save.
  if (asked && !titleEmpty) setAsked(false);
  const missing = asked && titleEmpty;
  const attempt = () => {
    if (saving) return;
    if (titleEmpty) {
      setAsked(true);
      form.current?.querySelector<HTMLInputElement>("input")?.focus();
      return;
    }
    if (empty) {
      onCancel();
      return;
    }
    setSaving(true);
    void onSave(edit).finally(() => {
      setSaving(false);
    });
  };
  const offerDescription = !describing && (prose.kind === "none" || prose.kind === "ready");

  return (
    <form
      ref={form}
      className="add-task task-edit"
      aria-label={t("task.editTitleOf", { title: row.title })}
      onSubmit={(event) => {
        event.preventDefault();
        attempt();
      }}
    >
      <div className="capture__row">
        <div className="capture__main">
          <TitleInput row={row} className="capture__input" invalid={missing ? missingId : undefined} onText={setTitle} onEnter={attempt} onEscape={cancel} />
          {describing && (
            <DescriptionBox
              vault={row.vault}
              initial={initialLines.join("\n")}
              autoFocus={prose.kind !== "ready" || initialLines.length === 0}
              onText={setDescription}
              onSave={attempt}
              onEscape={cancel}
            />
          )}
          {prose.kind === "failed" && <DescriptionUnreadable error={prose.error} />}
          <TaskBoxExtras
            vault={row.vault}
            picked={picked}
            onPicked={setPicked}
            onDescribe={
              offerDescription
                ? () => {
                    setDescribing(true);
                  }
                : undefined
            }
          />
        </div>
        {open && <CaptureStatusButton vault={row.vault} value={status} onChange={setStatus} label={t("status.menu", { title: row.title })} />}
      </div>
      {missing && (
        <p id={missingId} className="dialog__note dialog__note--error" role="alert">
          {t("addTask.titleNeeded")}
        </p>
      )}
      <div className="add-task__actions">
        {describing && <span className="add-task__hint">{t("detail.descriptionHint", { mod: keyboard === "mac" ? "⌘" : t("shortcut.mod") })}</span>}
        <button type="button" className="button" disabled={saving} onClick={cancel}>
          {t("capture.cancel")}
        </button>
        <button type="submit" className="button button--primary" disabled={saving || titleEmpty}>
          {t("detail.saveDescription")}
        </button>
      </div>
    </form>
  );
}

/** Why the box offers no description: it couldn't be read, so it is edited in the opened task. */
function DescriptionUnreadable({ error }: { readonly error: CoreError }) {
  const t = useT();
  const list = useList();
  return (
    <p className="dialog__note dialog__note--error" role="alert">
      {t("task.descriptionUnreadable", { reason: errorReason(t, list, error) })}
    </p>
  );
}
