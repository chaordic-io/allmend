// SPDX-License-Identifier: AGPL-3.0-or-later
// "Attach file" for a task, and the files picked for one not added yet (R-3.6.39; decision
// 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o).
import { useRef } from "react";
import { useT } from "../../i18n/useT";

/** A paperclip, drawn as the app's other line icons are. */
export function PaperclipIcon() {
  return (
    <svg className="task-files__icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M20 11.5l-7.8 7.8a5 5 0 0 1-7.1-7.1l8.5-8.5a3.3 3.3 0 0 1 4.7 4.7l-8.5 8.5a1.7 1.7 0 0 1-2.4-2.4l7.8-7.8" />
    </svg>
  );
}

/** "Attach file": opens the system's file picker (several files at once) and gives what was picked. */
export function AttachFileButton({
  className,
  disabled = false,
  onFiles,
}: {
  readonly className: string;
  readonly disabled?: boolean;
  readonly onFiles: (files: readonly File[]) => void;
}) {
  const t = useT();
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <button
        type="button"
        className={className}
        disabled={disabled}
        onClick={() => {
          input.current?.click();
        }}
      >
        <PaperclipIcon />
        {t("attach.button")}
      </button>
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

/** The files picked for a task being added, each with a button that takes it off again. */
export function FileChips({ files, onRemove }: { readonly files: readonly File[]; readonly onRemove: (file: File) => void }) {
  const t = useT();
  if (files.length === 0) return null;
  return (
    <ul className="task-files" aria-label={t("detail.attachments")}>
      {files.map((file, i) => (
        <li key={`${String(i)}:${file.name}`} className="task-files__chip">
          <PaperclipIcon />
          <span className="task-files__name">{file.name}</span>
          <button
            type="button"
            className="task-files__remove"
            aria-label={t("task.removeFile", { name: file.name })}
            onClick={() => {
              onRemove(file);
            }}
          >
            <svg className="task-files__icon" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M6 6l12 12M18 6L6 18" />
            </svg>
          </button>
        </li>
      ))}
    </ul>
  );
}
