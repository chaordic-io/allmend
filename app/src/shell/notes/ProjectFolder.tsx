// SPDX-License-Identifier: AGPL-3.0-or-later
// The folder a new project is made in (R-3.7.15): saving a capture whose `#Name` is a new project
// asks for the folder, offering every folder of the vault's notes tree with the vault's root
// selected (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
// "New project" asks for a name only and makes it at the vault's top level (R-3.6.43,
// docs/decisions/2026-12-04-new-project-asks-only-for-a-name.md).
import { useEffect, useId, useRef, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { Dialog } from "../Dialog";
import { useLoad } from "../useLoad";
import { NameDialog } from "./NotesDialogs";
import { folderPaths } from "./tree";

/** The folders of `vault`'s notes tree as `[path, label]`, the root ("Top level") first; just
 * the root until they are read, so the root is offered (and selected) at once. */
function useFolders(vault: VaultId): readonly (readonly [string, string])[] {
  const t = useT();
  const core = useCore();
  const folders = useLoad(() => core.listFolders(vault), [core, vault]);
  const paths = folderPaths(folders.status === "ready" ? folders.value : []);
  return paths.map((p) => [p, p === "" ? t("notes.topLevel") : p] as const);
}

/** The folder field: every folder of the vault, `value` selected. */
function FolderSelect({ vault, label, value, onChange }: { readonly vault: VaultId; readonly label: string; readonly value: string; readonly onChange: (folder: string) => void }) {
  const folders = useFolders(vault);
  return (
    <select
      className="project-folder"
      aria-label={label}
      value={value}
      onChange={(event) => {
        onChange(event.target.value);
      }}
    >
      {folders.map(([path, text]) => (
        <option key={path} value={path}>
          {text}
        </option>
      ))}
    </select>
  );
}

/**
 * "New project" (R-3.6.43): a name only; the project is made at the vault's top level. A project
 * deeper down is a folder marked as one in the notes tree (product owner 2026-12-04: the folder
 * choice crowded the name field, and "Mark as project" covers the rest).
 */
export function NewProjectDialog({ onSave, onClose }: { readonly onSave: (name: string) => void; readonly onClose: () => void }) {
  const t = useT();
  return <NameDialog title={t("project.new")} onSave={onSave} onClose={onClose} />;
}

/**
 * Saving a capture whose `#Name` is a new project (R-3.7.15): "New project “<name>” in:" with
 * the vault's root selected; Enter (or Save) keeps the folder shown, Cancel goes back to the
 * capture unsaved. A form of its own, for a dialog that holds it (`titleId` its heading's id).
 */
export function ProjectFolderQuestion({
  vault,
  name,
  titleId,
  busy = false,
  onPick,
  onCancel,
}: {
  readonly vault: VaultId;
  readonly name: string;
  readonly titleId: string;
  /** The save is in flight: Save is disabled, so a second Enter or click saves nothing more. */
  readonly busy?: boolean;
  readonly onPick: (folder: string) => void;
  readonly onCancel: () => void;
}) {
  const t = useT();
  const [folder, setFolder] = useState("");
  const save = useRef<HTMLButtonElement>(null);
  // Save takes the focus the question is asked with, so Enter keeps the folder selected.
  useEffect(() => {
    save.current?.focus();
  }, []);
  const title = t("capture.projectFolder", { name });
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (!busy) onPick(folder);
      }}
      onKeyDown={(event) => {
        // The list it is in never acts on these keys (Tab is the dialog's); Escape goes back to
        // the capture.
        if (event.key !== "Tab") event.stopPropagation();
        if (event.key === "Escape") {
          event.preventDefault();
          onCancel();
        }
      }}
    >
      <h2 id={titleId} className="dialog__title">
        {title}
      </h2>
      <FolderSelect vault={vault} label={title} value={folder} onChange={setFolder} />
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onCancel}>
          {t("capture.cancel")}
        </button>
        <button ref={save} type="submit" className="button button--primary" disabled={busy}>
          {t("notes.save")}
        </button>
      </div>
    </form>
  );
}

/** [`ProjectFolderQuestion`] in a dialog of its own (an "Add task" row in a list). */
export function ProjectFolderDialog(props: Omit<Parameters<typeof ProjectFolderQuestion>[0], "titleId">) {
  const titleId = useId();
  return (
    <Dialog labelledBy={titleId} onClose={props.onCancel} initialFocus="button[type='submit']">
      <ProjectFolderQuestion {...props} titleId={titleId} />
    </Dialog>
  );
}
