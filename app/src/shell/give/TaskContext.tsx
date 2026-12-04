// SPDX-License-Identifier: AGPL-3.0-or-later
// The detail panel's "Context" (R-3.6.85): the task's `Context:` list (R-3.1.72) as the core reads
// it into the pack's attached tier (R-3.10.34), "Edit context", and "Give this to an agent".
import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useRevision } from "../AppState";
import { useLoad } from "../useLoad";
import { itemKey } from "./context";
import { EditContextDialog, GiveDialog } from "./GiveDialog";

export function TaskContext({ row }: { readonly row: TaskRow }) {
  const t = useT();
  const core = useCore();
  const headingId = useId();
  const [open, setOpen] = useState<"none" | "edit" | "give">("none");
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
            {attached.map((item) => (
              <li key={itemKey(item)}>{item.kind === "text" ? item.text : item.title}</li>
            ))}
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
