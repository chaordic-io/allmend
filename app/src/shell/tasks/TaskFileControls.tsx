// SPDX-License-Identifier: AGPL-3.0-or-later
// Attaching to a task (R-3.6.39; decision
// 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list): one "Attach" menu, the
// same where a task is added and in the opened task (File…, Note…, New note), the files and notes
// picked for a task not added yet, and the opened task's attached files and notes as cards.
import { useRef } from "react";
import type { NotePath } from "../../core/types";
import { useT } from "../../i18n/useT";
import { RowMenu, type MenuItem } from "./RowMenu";

/** A paperclip, drawn as the app's other line icons are. */
export function PaperclipIcon() {
  return (
    <svg className="task-files__icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M20 11.5l-7.8 7.8a5 5 0 0 1-7.1-7.1l8.5-8.5a3.3 3.3 0 0 1 4.7 4.7l-8.5 8.5a1.7 1.7 0 0 1-2.4-2.4l7.8-7.8" />
    </svg>
  );
}

/** A note, drawn as the app's other line icons are. */
export function NoteIcon() {
  return (
    <svg className="task-files__icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M7 3h7l5 5v13H7z" />
      <path d="M14 3v5h5M10 13h6M10 17h6" />
    </svg>
  );
}

/**
 * "Attach": a menu of File… (the system's file picker, several files at once), Note… and, where
 * offered, New note. Picked files go to `onFiles`; the others are the owner's to do.
 */
export function AttachMenu({
  className,
  disabled = false,
  onFiles,
  onNote,
  onNewNote,
}: {
  readonly className: string;
  readonly disabled?: boolean;
  readonly onFiles: (files: readonly File[]) => void;
  readonly onNote: () => void;
  readonly onNewNote?: () => void;
}) {
  const t = useT();
  const input = useRef<HTMLInputElement>(null);
  const items: MenuItem[] = [
    {
      key: "file",
      label: t("attach.file"),
      onSelect: () => {
        input.current?.click();
      },
    },
    { key: "note", label: t("attach.note"), onSelect: onNote },
    ...(onNewNote === undefined ? [] : [{ key: "newNote", label: t("attach.newNote"), onSelect: onNewNote }]),
  ];
  return (
    <>
      {disabled ? (
        <button type="button" className={className} disabled>
          <PaperclipIcon />
          {t("attach.menu")}
        </button>
      ) : (
        <RowMenu label={t("attach.menu")} items={items} tabbable className="attach-menu" buttonClassName={className}>
          <PaperclipIcon />
          {t("attach.menu")}
        </RowMenu>
      )}
      <input
        ref={input}
        type="file"
        multiple
        hidden
        data-testid="task-attach-input"
        onChange={(event) => {
          const files = [...(event.currentTarget.files ?? [])];
          event.currentTarget.value = "";
          if (files.length > 0) onFiles(files);
        }}
      />
    </>
  );
}

/** A note picked for a task being added. */
export interface PickedNote {
  readonly path: NotePath;
  readonly title: string;
}

/** The × that takes an attached or picked item off, named for the item. */
export function RemoveButton({ name, onRemove, className = "task-files__remove" }: { readonly name: string; readonly onRemove: () => void; readonly className?: string }) {
  const t = useT();
  return (
    <button type="button" className={className} aria-label={t("task.removeFile", { name })} onClick={onRemove}>
      <svg className="task-files__icon" viewBox="0 0 24 24" aria-hidden="true">
        <path d="M6 6l12 12M18 6L6 18" />
      </svg>
    </button>
  );
}

/**
 * What is picked for a task being added, each with a button that takes it off again: the files,
 * the notes, and the new note to make for it.
 */
export function PendingChips({
  files,
  notes,
  newNote,
  onRemoveFile,
  onRemoveNote,
  onRemoveNewNote,
}: {
  readonly files: readonly File[];
  readonly notes: readonly PickedNote[];
  readonly newNote: boolean;
  readonly onRemoveFile: (file: File) => void;
  readonly onRemoveNote: (note: PickedNote) => void;
  readonly onRemoveNewNote: () => void;
}) {
  const t = useT();
  if (files.length === 0 && notes.length === 0 && !newNote) return null;
  return (
    <ul className="task-files" aria-label={t("detail.attached")}>
      {files.map((file, i) => (
        <li key={`f${String(i)}:${file.name}`} className="task-files__chip">
          <PaperclipIcon />
          <span className="task-files__name">{file.name}</span>
          <RemoveButton
            name={file.name}
            onRemove={() => {
              onRemoveFile(file);
            }}
          />
        </li>
      ))}
      {notes.map((note) => (
        <li key={`n:${note.path}`} className="task-files__chip">
          <NoteIcon />
          <span className="task-files__name">{note.title}</span>
          <RemoveButton
            name={note.title}
            onRemove={() => {
              onRemoveNote(note);
            }}
          />
        </li>
      ))}
      {newNote && (
        <li className="task-files__chip">
          <NoteIcon />
          <span className="task-files__name">{t("attach.newNote")}</span>
          <RemoveButton name={t("attach.newNote")} onRemove={onRemoveNewNote} />
        </li>
      )}
    </ul>
  );
}
