// SPDX-License-Identifier: AGPL-3.0-or-later
// A project that doesn't exist yet (R-3.7.15): a capture, an "Add task" row, a title edit or the
// editor asks "Create project “Name”?", with its name and the folder it is made in, every folder of
// the vault's notes tree offered with the vault's top level first and selected
// (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md,
// docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md).
// "New project" asks for a name only and makes it at the vault's top level (R-3.6.43,
// docs/decisions/2026-12-04-new-project-asks-only-for-a-name.md).
import { useEffect, useId, useRef, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { Dialog } from "../Dialog";
import { afterPaint } from "../tasks/optimistic";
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

/** The answer to "Create project “Name”?": make it under `name` in `folder` ("": top level), or don't add one. */
export type ProjectAnswer = { readonly kind: "create"; readonly name: string; readonly folder: string } | { readonly kind: "drop" };

/** What a capture or a title edit sends for `answer` (R-3.7.15): `create` with its name (when changed from `asked`) and folder, or `drop`. */
export function answerFields(answer: ProjectAnswer, asked: string): { readonly unknown_project: "create" | "drop"; readonly project_name?: string; readonly project_folder?: string } {
  if (answer.kind === "drop") return { unknown_project: "drop" };
  return {
    unknown_project: "create",
    ...(answer.name === asked ? {} : { project_name: answer.name }),
    ...(answer.folder === "" ? {} : { project_folder: answer.folder }),
  };
}

/**
 * A task is about to get a project that doesn't exist (R-3.7.15; docs/proposals/open-vaults-and-unknown-projects.md,
 * docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md): "Create project “<name>”?"
 * with its name (prefilled, editable) and its folder (Top level first and selected), then **Create
 * project** or **Don't add a project**. Enter (Create project has the focus) makes it at the top
 * level under the name shown; Cancel or Escape goes back unsaved. A form of its own, for a dialog
 * that holds it (`titleId` its heading's id).
 */
export function CreateProjectQuestion({
  vault,
  name,
  titleId,
  busy = false,
  onAnswer,
  onCancel,
}: {
  readonly vault: VaultId;
  /** The name typed (`#Name`), or a `@project(key)` token's value: the name field starts with it. */
  readonly name: string;
  readonly titleId: string;
  /** The save is in flight: the answers are disabled, so a second Enter or click saves nothing more. */
  readonly busy?: boolean;
  readonly onAnswer: (answer: ProjectAnswer) => void;
  readonly onCancel: () => void;
}) {
  const t = useT();
  const [folder, setFolder] = useState("");
  const [projectName, setProjectName] = useState(name);
  const create = useRef<HTMLButtonElement>(null);
  const nameId = useId();
  /**
   * The question has been seen: painted, or a key pressed or a pointer put down in it. Until then
   * nothing answers it. The Enter that saved the text asking it goes on (as a keypress, in the
   * same moment) to Create project once that has the focus, which would answer before the
   * question was seen (regression, e2e captureNewProject). Once painted, a bare click answers, as
   * a screen reader, voice control or switch access sends one (review app-ui#1).
   */
  const armed = useRef(false);
  // Create project takes the focus the question is asked with, so Enter makes it as shown.
  useEffect(() => {
    create.current?.focus();
    let gone = false;
    void afterPaint().then(() => {
      if (!gone) armed.current = true;
    });
    return () => {
      gone = true;
    };
  }, []);
  const named = projectName.trim();
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (armed.current && !busy && named !== "") onAnswer({ kind: "create", name: named, folder });
      }}
      onPointerDown={() => {
        armed.current = true;
      }}
      onKeyDown={(event) => {
        armed.current = true;
        // The list or editor it is over never acts on these keys (Tab is the dialog's); Escape
        // goes back to the text.
        if (event.key !== "Tab") event.stopPropagation();
        if (event.key === "Escape") {
          event.preventDefault();
          onCancel();
        }
      }}
    >
      <h2 id={titleId} className="dialog__title">
        {t("project.createTitle", { name })}
      </h2>
      <div className="field-stack">
        <label htmlFor={nameId}>{t("project.createName")}</label>
        <input
          id={nameId}
          className="capture__input"
          type="text"
          value={projectName}
          onChange={(event) => {
            setProjectName(event.target.value);
          }}
        />
        <label className="field-stack">
          {t("project.createFolder")}
          <FolderSelect vault={vault} label={t("project.createFolder")} value={folder} onChange={setFolder} />
        </label>
      </div>
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onCancel}>
          {t("capture.cancel")}
        </button>
        <button
          type="button"
          className="button"
          disabled={busy}
          onClick={() => {
            if (armed.current) onAnswer({ kind: "drop" });
          }}
        >
          {t("project.createNo")}
        </button>
        <button ref={create} type="submit" className="button button--primary" disabled={busy || named === ""}>
          {t("project.createYes")}
        </button>
      </div>
    </form>
  );
}

/** {@link CreateProjectQuestion} in a dialog of its own (an "Add task" row, a title edit, the editor). */
export function CreateProjectDialog(props: Omit<Parameters<typeof CreateProjectQuestion>[0], "titleId">) {
  const titleId = useId();
  return (
    <Dialog labelledBy={titleId} onClose={props.onCancel} initialFocus="button[type='submit']">
      <CreateProjectQuestion {...props} titleId={titleId} />
    </Dialog>
  );
}
