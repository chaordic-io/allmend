// SPDX-License-Identifier: AGPL-3.0-or-later
// The opened task's description and attachments (R-3.6.167, R-3.6.39; decision
// 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o). Read first: the text
// with its links, which open, and the files under it. A click on the text, or "Edit", edits it in
// the description box with Save and Cancel: Ctrl/Cmd+Enter saves, Escape cancels, and focus leaving
// the section saves, so nothing typed is lost. A press anywhere in the section but the box keeps
// focus in the box, so a press on Cancel (or on the hint, or the heading) is not focus leaving: in
// WebKit a pressed button takes no focus. "Attach file" adds files to the vault and links them on
// lines of the description, as it reads when they are in; while they are added the text is not
// edited, so neither write undoes the other. The core writes both (`set_description`); the UI writes no markdown.
import { useRef, useState, type MouseEvent } from "react";
import { useCore } from "../../core/CoreProvider";
import type { LinkRef, NotePath, TaskDetail } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { AttachmentList } from "../attachments/Attachments";
import { useLoad } from "../useLoad";
import { descriptionLines } from "./description";
import { DescriptionBox } from "./DescriptionBox";
import { commentMarks } from "./TaskComments";
import { AttachFileButton } from "./TaskFileControls";
import { useAddTaskFiles, useSayNotLinked, withLinks } from "./taskFiles";
import { TitleText } from "./TitleText";
import { refOf, type ApplyOps } from "./useTaskActions";

export function TaskDescriptionSection({
  detail,
  apply,
  onLink,
  onOpenPdf,
}: {
  readonly detail: TaskDetail;
  readonly apply: ApplyOps;
  readonly onLink: (link: LinkRef) => void;
  readonly onOpenPdf: (path: NotePath) => void;
}) {
  const t = useT();
  const core = useCore();
  const keyboard = useKeyboardPlatform();
  const addTaskFiles = useAddTaskFiles();
  const sayNotLinked = useSayNotLinked();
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
  /** Writes the box's text when it changed; the box stays open, its text kept, when the write fails. */
  const save = async () => {
    if (busy) return;
    const lines = descriptionLines(draft.current);
    if (lines.join("\n") === text) {
      setEditing(false);
      return;
    }
    setBusy(true);
    const result = await apply(row, [{ kind: "set_description", task: refOf(row), lines }]);
    setBusy(false);
    if (result !== null) setEditing(false);
  };
  const attach = async (files: readonly File[]) => {
    setBusy(true);
    try {
      const { links, added } = await addTaskFiles(row.vault, row.path, files);
      if (links.length === 0) return;
      // The description as it is now, not as it was when the files were picked: it may have
      // changed while they were copied (another device, an agent), and that text is kept.
      const linked = await core.getTask(refOf(row)).then(
        (now) => apply(row, [{ kind: "set_description", task: refOf(row), lines: withLinks(now.description, links) }], () => true),
        () => null,
      );
      if (linked === null) sayNotLinked(added, row.title);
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
            <AttachFileButton className="link-button task-files__attach" disabled={busy} onFiles={(files) => void attach(files)} />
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
      {detail.attachments.length > 0 && (
        <>
          <h4 className="detail__description-files">{t("detail.attachments")}</h4>
          <AttachmentList vault={row.vault} paths={detail.attachments} onOpenPdf={onOpenPdf} />
        </>
      )}
    </section>
  );
}
