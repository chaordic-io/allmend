// SPDX-License-Identifier: AGPL-3.0-or-later
// The opened task's attached files and notes (R-3.6.39; decision
// 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list): one list of cards, the
// files (an image as a small picture of itself, any other file by its type) and then the notes,
// each opening what it shows. What its `Context:` list holds can be taken off there (the core's
// `set_context` with the link the core writes, with Undo); a file linked from the description's
// text stays until the text changes.
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { ContextPack, NotePath, TaskDetail, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useInVault } from "../AppState";
import { useFileUrl, useOpenAttachment } from "../attachments/Attachments";
import { extensionOf, fileNameOf, formatSize, kindOf } from "../attachments/files";
import { useReportError } from "../CoreErrorMessage";
import { isAttachedCard } from "../give/context";
import { go } from "../go";
import { useLoad, type Load } from "../useLoad";
import { NoteIcon, RemoveButton } from "./TaskFileControls";
import { refOf, useUndoToast, type ApplyOps } from "./useTaskActions";

/** The file's type in a badge. */
function TypeBadge({ path }: { readonly path: NotePath }) {
  return (
    <span className="attached-card__thumb attached-card__thumb--type" aria-hidden="true">
      {extensionOf(path).toUpperCase().slice(0, 4)}
    </span>
  );
}

/** A small picture of an image, its type in a badge until it is read (or when it can't be). */
function ImageThumb({ vault, path }: { readonly vault: VaultId; readonly path: NotePath }) {
  const url = useFileUrl(vault, path);
  return url.status === "ready" ? <img className="attached-card__thumb" src={url.value} alt="" /> : <TypeBadge path={path} />;
}

function FileThumb({ vault, path }: { readonly vault: VaultId; readonly path: NotePath }) {
  return kindOf(path) === "image" ? <ImageThumb vault={vault} path={path} /> : <TypeBadge path={path} />;
}

/** A file's size, from the core, once it is known. */
function FileSize({ vault, path }: { readonly vault: VaultId; readonly path: NotePath }) {
  const intl = useIntl();
  const core = useCore();
  const info = useLoad(() => core.fileInfo(vault, path), [core, vault, path]);
  return info.status === "ready" ? <span className="attached-card__meta">{formatSize(intl, info.value.size)}</span> : null;
}

/** Nothing to do before a card opens. */
const opened = () => Promise.resolve(true);

export function TaskAttached({
  detail,
  pack,
  apply,
  onOpenPdf,
  beforeOpen,
}: {
  readonly detail: TaskDetail;
  /** The task's `Context:` list (the pack's attached tier), so what it holds can be taken off there. */
  readonly pack: Load<ContextPack>;
  readonly apply: ApplyOps;
  readonly onOpenPdf: (path: NotePath) => void;
  /**
   * Runs before a card opens what it shows, which may leave the task (the description being edited
   * is saved first: never lose an edit); the card opens nothing when it answers false.
   */
  readonly beforeOpen: (() => Promise<boolean>) | null;
}) {
  const t = useT();
  const core = useCore();
  const inVault = useInVault();
  const report = useReportError();
  const undoToast = useUndoToast();
  const row = detail.task;
  const openAttachment = useOpenAttachment(row.vault);
  const listed = new Set(pack.status === "ready" ? pack.value.items.filter(isAttachedCard).map((i) => i.path) : []);
  if (detail.attachments.length === 0 && detail.notes.length === 0) return null;
  const remove = async (target: { readonly kind: "file" | "note"; readonly path: NotePath }, name: string) => {
    let link: string;
    try {
      link = await core.linkFor(row.vault, row.path, target, null, false);
    } catch (raw: unknown) {
      report(raw);
      return;
    }
    const result = await apply(row, [{ kind: "set_context", task: refOf(row), add: [], remove: [link] }]);
    if (result !== null) undoToast(row.vault, result, t("attached.removed", { name }));
  };
  return (
    <>
      <h4 className="detail__description-files">{t("detail.attached")}</h4>
      <ul className="attached-cards" aria-label={t("detail.attached")}>
        {detail.attachments.map((path) => {
          const name = fileNameOf(path);
          return (
            <li key={`f:${path}`} className="attached-card">
              <button
                type="button"
                className="attached-card__open"
                aria-label={t("attach.open", { name })}
                title={path}
                onClick={() =>
                  void (beforeOpen ?? opened)().then((ok) => {
                    if (!ok) return;
                    if (kindOf(path) === "pdf") onOpenPdf(path);
                    else openAttachment(path);
                  })
                }
              >
                <FileThumb vault={row.vault} path={path} />
                <span className="attached-card__text">
                  <span className="attached-card__name">{name}</span>
                  <FileSize vault={row.vault} path={path} />
                </span>
              </button>
              {listed.has(path) && <RemoveButton className="attached-card__remove" name={name} onRemove={() => void remove({ kind: "file", path }, name)} />}
            </li>
          );
        })}
        {detail.notes.map((note) => {
          const href = formatHash({ section: "notes", path: note.path, ...inVault(row.vault) });
          return (
          <li key={`n:${note.path}`} className="attached-card">
            <a
              className="attached-card__open"
              href={href}
              title={note.path}
              onClick={(event) => {
                if (beforeOpen === null) return;
                // The link leaves the task: what is being typed is saved first.
                event.preventDefault();
                void beforeOpen().then((ok) => {
                  if (ok) go(href);
                });
              }}
            >
              <span className="attached-card__thumb attached-card__thumb--note">
                <NoteIcon />
              </span>
              <span className="attached-card__text">
                <span className="attached-card__name">{note.title}</span>
                <span className="attached-card__meta">{t("attached.note")}</span>
              </span>
            </a>
            {listed.has(note.path) && <RemoveButton className="attached-card__remove" name={note.title} onRemove={() => void remove({ kind: "note", path: note.path }, note.title)} />}
          </li>
          );
        })}
      </ul>
    </>
  );
}
