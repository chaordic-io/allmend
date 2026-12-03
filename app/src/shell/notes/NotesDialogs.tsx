// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useState, type ReactNode } from "react";
import { useT } from "../../i18n/useT";
import { Dialog } from "../Dialog";

/** Asks for a name: a new note, folder or project, or a rename. Save is offered once a name is
 * typed. `children` are more fields after the name (a new project's folder). */
export function NameDialog({
  title,
  initial = "",
  onSave,
  onClose,
  children,
}: {
  readonly title: string;
  readonly initial?: string;
  readonly onSave: (name: string) => void;
  readonly onClose: () => void;
  readonly children?: ReactNode;
}) {
  const t = useT();
  const titleId = useId();
  const [value, setValue] = useState(initial);
  const name = value.trim();
  return (
    <Dialog labelledBy={titleId} onClose={onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (name === "") return;
          if (name === initial) onClose();
          else onSave(name);
        }}
      >
        <h2 id={titleId} className="dialog__title">
          {title}
        </h2>
        <input
          className="capture__input"
          aria-label={t("notes.name")}
          value={value}
          onChange={(event) => {
            setValue(event.target.value);
          }}
        />
        {children}
        <div className="dialog__actions">
          <button type="button" className="button" onClick={onClose}>
            {t("capture.cancel")}
          </button>
          <button type="submit" className="button button--primary" disabled={name === ""}>
            {t("notes.save")}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

/** A titled dialog with its body and Cancel, then `action` (Move and Delete share it, as does "Forget what agents read"). */
export function ChoiceDialog({
  title,
  body,
  action,
  onClose,
}: {
  readonly title: string;
  /** The dialog's body, given the title's id to label a list by. */
  readonly body: (titleId: string) => ReactNode;
  readonly action?: ReactNode;
  readonly onClose: () => void;
}) {
  const t = useT();
  const titleId = useId();
  return (
    <Dialog labelledBy={titleId} onClose={onClose}>
      <h2 id={titleId} className="dialog__title">
        {title}
      </h2>
      {body(titleId)}
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onClose}>
          {t("capture.cancel")}
        </button>
        {action}
      </div>
    </Dialog>
  );
}

/** "Move to…": the folders it can go to, the top level first. */
export function MoveDialog({
  name,
  folders,
  onPick,
  onClose,
}: {
  readonly name: string;
  /** `[path, label]`, in the order to offer them. */
  readonly folders: readonly (readonly [string, string])[];
  readonly onPick: (folder: string) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  return (
    <ChoiceDialog
      title={t("notes.moveTitle", { name })}
      onClose={onClose}
      body={(titleId) => (
        <ul className="picker" aria-labelledby={titleId}>
          {folders.map(([path, label]) => (
            <li key={path}>
              <button
                type="button"
                className="picker__option"
                onClick={() => {
                  onPick(path);
                }}
              >
                {label}
              </button>
            </li>
          ))}
        </ul>
      )}
    />
  );
}

/** Asks before deleting (06 "Notes tree"): what goes, and that it can be undone. */
/** What each kind of row's Delete says goes with it (R-3.6.42, R-3.6.62). */
const DELETE_BODY = { folder: "notes.deleteFolderBody", note: "notes.deleteNoteBody", file: "notes.deleteFileBody" } as const;

export function DeleteDialog({
  name,
  kind,
  onConfirm,
  onClose,
}: {
  readonly name: string;
  readonly kind: "folder" | "note" | "file";
  readonly onConfirm: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  return (
    <ChoiceDialog
      title={t("notes.deleteTitle", { name })}
      onClose={onClose}
      body={() => <p>{t(DELETE_BODY[kind])}</p>}
      action={
        <button type="button" className="button button--primary" onClick={onConfirm}>
          {t("notes.delete")}
        </button>
      }
    />
  );
}
