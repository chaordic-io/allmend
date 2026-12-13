// SPDX-License-Identifier: AGPL-3.0-or-later
// The opened task's description and attachments (R-3.6.167, R-3.6.39; decision
// 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o). Read first: the text
// with its links, which open, and the files under it. A click on the text, or "Edit", edits it in
// the description box with Save and Cancel: Ctrl/Cmd+Enter saves, Escape cancels, and focus leaving
// the section saves, so nothing typed is lost. A press anywhere in the section but the box keeps
// focus in the box, so a press on Cancel (or on the hint, or the heading) is not focus leaving: in
// WebKit a pressed button takes no focus. "Attach" (File…, Note…, New note; decision
// 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list) attaches to the task's
// `Context:` list, never to the text, and the attached files and notes show as cards under it.
// The core writes everything (`set_description`, `attachToTask`, `set_context`); the UI writes no markdown.
import { useRef, useState, type MouseEvent } from "react";
import { useCore } from "../../core/CoreProvider";
import type { ContextPack, LinkRef, NotePath, TaskDetail } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { go } from "../go";
import { useLoad, type Load } from "../useLoad";
import { descriptionLines } from "./description";
import { DescriptionBox } from "./DescriptionBox";
import { commentMarks } from "./TaskComments";
import { TaskAttached } from "./TaskAttached";
import { AttachMenu } from "./TaskFileControls";
import { useAttachFiles } from "./taskFiles";
import { LinkNoteDialog, useTaskNotes } from "./TaskNotes";
import { TitleText } from "./TitleText";
import { refOf, type ApplyOps } from "./useTaskActions";

export function TaskDescriptionSection({
  detail,
  pack,
  apply,
  onLink,
  onOpenPdf,
}: {
  readonly detail: TaskDetail;
  /** The task's `Context:` list (the pack's attached tier), for its attached cards. */
  readonly pack: Load<ContextPack>;
  readonly apply: ApplyOps;
  readonly onLink: (link: LinkRef) => void;
  readonly onOpenPdf: (path: NotePath) => void;
}) {
  const t = useT();
  const core = useCore();
  const keyboard = useKeyboardPlatform();
  const attachFiles = useAttachFiles();
  const { newNote } = useTaskNotes();
  const { bump } = useAppState();
  const inVault = useInVault();
  const [pickingNote, setPickingNote] = useState(false);
  const row = detail.task;
  const text = detail.description.join("\n");
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const draft = useRef(text);
  const section = useRef<HTMLElement>(null);
  // The links in the text, from the core's parse of it (only the core reads markdown), as a comment's.
  const parsed = useLoad(() => core.parseNote(row.path, text), [core, row.path, text]);
  const marks = parsed.status === "ready" ? commentMarks(parsed.value) : [];

  const edit = () => {
    if (busy) return;
    draft.current = text;
    setEditing(true);
  };
  /**
   * Writes the box's text when it changed; the box stays open, its text kept, when the write fails.
   * Answers whether the text is saved (or needed no write).
   */
  const save = async (): Promise<boolean> => {
    if (busy) return false;
    const lines = descriptionLines(draft.current);
    if (lines.join("\n") === text) {
      setEditing(false);
      return true;
    }
    setBusy(true);
    const result = await apply(row, [{ kind: "set_description", task: refOf(row), lines }]);
    setBusy(false);
    if (result !== null) setEditing(false);
    return result !== null;
  };
  // The core attaches each file to the list in one write; the text is not touched, so an edit
  // of it and an attach never undo each other.
  const attach = async (files: readonly File[]) => {
    setBusy(true);
    try {
      if ((await attachFiles(refOf(row), files)) > 0) bump();
    } finally {
      setBusy(false);
    }
  };
  /** A click on the text edits it; a click on one of its links opens the link instead. */
  const clickText = (event: MouseEvent<HTMLElement>) => {
    if (event.target instanceof Element && event.target.closest("a, button") !== null) return;
    edit();
  };

  return (
    <section
      ref={section}
      className="detail__section detail__description"
      // While editing, a press on anything in the section but the box keeps focus in the box, so
      // it is not focus leaving (Save, Cancel, the hint; WebKit focuses no pressed button).
      onMouseDown={(event) => {
        if (editing && !(event.target instanceof HTMLTextAreaElement)) event.preventDefault();
      }}
      // Focus leaving the section while editing saves what was typed (never lose an edit).
      onBlur={(event) => {
        if (!editing) return;
        const next = event.relatedTarget;
        if (next instanceof Node && section.current?.contains(next) === true) return;
        void save();
      }}
    >
      <div className="detail__description-head">
        <h3>{t("detail.description")}</h3>
        {!editing && (
          <div className="detail__description-actions">
            {text !== "" && (
              <button type="button" className="link-button" disabled={busy} onClick={edit}>
                {t("detail.editDescription")}
              </button>
            )}
            <AttachMenu
              className="link-button task-files__attach"
              disabled={busy}
              onFiles={(files) => void attach(files)}
              onNote={() => {
                setPickingNote(true);
              }}
              onNewNote={() =>
                void newNote(row).then((created) => {
                  if (created !== null) go(formatHash({ section: "notes", path: created, ...inVault(row.vault) }));
                })
              }
            />
          </div>
        )}
      </div>
      {editing ? (
        <>
          <DescriptionBox
            vault={row.vault}
            initial={text}
            autoFocus
            onText={(next) => {
              draft.current = next;
            }}
            onSave={() => void save()}
            onEscape={() => {
              setEditing(false);
            }}
          />
          <div className="detail__description-buttons">
            <span className="add-task__hint">{t("detail.descriptionHint", { mod: keyboard === "mac" ? "⌘" : t("shortcut.mod") })}</span>
            <button
              type="button"
              className="button"
              onClick={() => {
                setEditing(false);
              }}
            >
              {t("capture.cancel")}
            </button>
            <button type="button" className="button button--primary" disabled={busy} onClick={() => void save()}>
              {t("detail.saveDescription")}
            </button>
          </div>
        </>
      ) : text === "" ? (
        <button type="button" className="detail__description-add" disabled={busy} onClick={edit}>
          {t("detail.descriptionPlaceholder")}
        </button>
      ) : (
        // A click is a pointer's shortcut to "Edit", the keyboard's way in.
        <p className="detail__description-text" onClick={clickText}>
          <TitleText title={text} marks={marks} place={row} focusable onLink={onLink} />
        </p>
      )}
      {/* While editing, a press on a card keeps focus in the box (above), so a card that opens
          something saves what was typed first: a note's card leaves the task. */}
      <TaskAttached detail={detail} pack={pack} apply={apply} onOpenPdf={onOpenPdf} beforeOpen={editing ? save : null} />
      {pickingNote && (
        <LinkNoteDialog
          row={row}
          onClose={() => {
            setPickingNote(false);
          }}
        />
      )}
    </section>
  );
}
