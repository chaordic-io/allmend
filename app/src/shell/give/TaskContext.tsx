// SPDX-License-Identifier: AGPL-3.0-or-later
// The detail panel's "Context" (R-3.6.85): the task's `Context:` list (R-3.1.72) as the core reads
// it into the pack's attached tier (R-3.10.34), but for the notes and files in it, which show as
// the task's attached cards under its description (R-3.6.39; decision
// 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list): its text for the agent
// and its tasks and headings, each task a link that opens it, then "Edit context" and "Give this
// to an agent". Notes are attached with the description's "Attach" menu.
import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { ContextEntry, ContextPack, TaskRef, TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useInVault, useRevision } from "../AppState";
import { useLoad, type Load } from "../useLoad";
import { isAttachedCard, itemKey } from "./context";
import { EditContextDialog, GiveDialog } from "./GiveDialog";

/**
 * The task's `Context:` list as the pack's attached tier, read once for the opened task: its
 * Context section and its attached cards both show it (app-ui#5). Read again as notes or files change.
 */
export function useAttachedTier(row: TaskRef): Load<ContextPack> {
  const core = useCore();
  const notesRev = useRevision("notes", "files");
  return useLoad(
    () => core.getTaskContext({ vault: row.vault, path: row.path, line: row.line, id: row.id }, { include: ["attached"] }),
    [core, row.vault, row.path, row.line, row.id, notesRev],
  );
}

export function TaskContext({ row, pack }: { readonly row: TaskRow; readonly pack: Load<ContextPack> }) {
  const t = useT();
  const inVault = useInVault();
  const headingId = useId();
  const [open, setOpen] = useState<"none" | "edit" | "give">("none");
  /** Where an item opens: a note (at its heading's line) or a task at its line; text opens nothing. */
  const hrefOf = (item: ContextEntry): string | null =>
    item.kind === "text" || item.kind === "change" ? null : formatHash({ section: "notes", path: item.path, ...(item.line === null ? {} : { line: item.line }), ...inVault(row.vault) });
  // Only the attached tier, but for the attached cards: a heading of a note stays here.
  const attached = pack.status === "ready" ? pack.value.items.filter((i) => i.tier === "attached" && !isAttachedCard(i)) : [];
  return (
    <section className="detail__section" aria-labelledby={headingId}>
      <h3 id={headingId}>{t("give.context")}</h3>
      {/* A pack that can't be read leaves the list out; the task itself still opens. */}
      {attached.length > 0 && (
        <ul className="mini-list">
          {attached.map((item) => {
            const href = hrefOf(item);
            return <li key={itemKey(item)}>{href === null ? (item.kind === "text" ? item.text : item.title) : <a href={href}>{item.title}</a>}</li>;
          })}
        </ul>
      )}
      <div className="detail__context-actions">
        <button
          type="button"
          className="button"
          onClick={() => {
            setOpen("edit");
          }}
        >
          {t("give.editContext")}
        </button>
        {row.status === "open" && (
          <button
            type="button"
            className="button"
            onClick={() => {
              setOpen("give");
            }}
          >
            {t("give.action")}
          </button>
        )}
      </div>
      {open === "edit" && (
        <EditContextDialog
          row={row}
          onClose={() => {
            setOpen("none");
          }}
        />
      )}
      {open === "give" && (
        <GiveDialog
          row={row}
          onClose={() => {
            setOpen("none");
          }}
        />
      )}
    </section>
  );
}
