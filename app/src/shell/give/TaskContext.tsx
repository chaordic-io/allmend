// SPDX-License-Identifier: AGPL-3.0-or-later
// The detail panel's "Context" (R-3.6.85): the task's `Context:` list (R-3.1.72) as the core reads
// it into the pack's attached tier (R-3.10.34), each note and task in it a link that opens it
// (R-3.6.159), "Edit context", "Link a note…", "New note for this task" (R-3.6.160) and "Give this
// to an agent".
import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { ContextEntry, TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useInVault, useRevision } from "../AppState";
import { go } from "../go";
import { LinkNoteDialog, useTaskNotes } from "../tasks/TaskNotes";
import { useLoad } from "../useLoad";
import { itemKey } from "./context";
import { EditContextDialog, GiveDialog } from "./GiveDialog";

export function TaskContext({ row }: { readonly row: TaskRow }) {
  const t = useT();
  const core = useCore();
  const inVault = useInVault();
  const { newNote } = useTaskNotes();
  const headingId = useId();
  const [open, setOpen] = useState<"none" | "edit" | "give" | "link">("none");
  /** Where an item opens: a note (at its heading's line) or a task at its line; text opens nothing. */
  const hrefOf = (item: ContextEntry): string | null =>
    item.kind === "text" || item.kind === "change" ? null : formatHash({ section: "notes", path: item.path, ...(item.line === null ? {} : { line: item.line }), ...inVault(row.vault) });
  // Only the attached tier: the panel shows the list, not the whole pack.
  const notesRev = useRevision("notes", "files");
  const pack = useLoad(
    () => core.getTaskContext({ vault: row.vault, path: row.path, line: row.line, id: row.id }, { include: ["attached"] }),
    [core, row.vault, row.path, row.line, row.id, notesRev],
  );
  const attached = pack.status === "ready" ? pack.value.items.filter((i) => i.tier === "attached") : [];
  return (
    <section className="detail__section" aria-labelledby={headingId}>
      <h3 id={headingId}>{t("give.context")}</h3>
      {/* A pack that can't be read leaves the list out; the task itself still opens. */}
      {pack.status === "ready" &&
        (attached.length === 0 ? (
          <p className="detail__empty">{t("give.noContext")}</p>
        ) : (
          <ul className="mini-list">
            {attached.map((item) => {
              const href = hrefOf(item);
              return <li key={itemKey(item)}>{href === null ? (item.kind === "text" ? item.text : item.title) : <a href={href}>{item.title}</a>}</li>;
            })}
          </ul>
        ))}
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
        <button
          type="button"
          className="button"
          onClick={() => {
            setOpen("link");
          }}
        >
          {t("taskNotes.link")}
        </button>
        <button
          type="button"
          className="button"
          onClick={() =>
            void newNote(row).then((created) => {
              if (created !== null) go(formatHash({ section: "notes", path: created, ...inVault(row.vault) }));
            })
          }
        >
          {t("taskNotes.new")}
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
      {open === "link" && (
        <LinkNoteDialog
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
