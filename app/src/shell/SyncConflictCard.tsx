// SPDX-License-Identifier: AGPL-3.0-or-later
// The conflict card for what a sync tool or git left (R-3.6.142): a tool's conflict copy of a
// note (R-3.1.86) or git's markers in it (R-3.1.87). Both versions side by side and what differs;
// Merge, Keep this or Keep the copy (the other side). Nothing is written until one is chosen; the
// choice is undone from its toast, newest change first.
import { useState } from "react";
import { useCore } from "../core/CoreProvider";
import { toCoreError } from "../core/errors";
import type { SyncConflict, SyncConflictChoice } from "../core/types";
import { useT } from "../i18n/useT";
import { useAppState } from "./AppState";
import { ConflictNoteLink } from "./ConflictCard";
import { useReportError } from "./CoreErrorMessage";
import { saveOpenEditor } from "./editor/openEditor";
import { Comparison } from "./history/Comparison";
import { SYNC_TOOL_NAMES } from "./syncTools";
import { useUndoToast } from "./tasks/useTaskActions";

/** A key for a conflict: its note and, for a copy, the copy. */
export function syncConflictKey(conflict: SyncConflict): string {
  return JSON.stringify([conflict.vault, conflict.path, conflict.source.kind === "copy" ? conflict.source.copy : null]);
}

/**
 * `onWritten` is called once the choice, or its undo, wrote the note: an editor showing the note
 * reads it again, as the core tells it of no write of its own (E13).
 */
export function SyncConflictCard({ conflict, showNote, onWritten }: { readonly conflict: SyncConflict; readonly showNote: boolean; readonly onWritten?: () => void }) {
  const t = useT();
  const core = useCore();
  const report = useReportError();
  const undoToast = useUndoToast();
  const { bump } = useAppState();
  // Busy for the versions a choice was sent for: once the core lists the conflict again with
  // other versions (a copy the tool rewrote after the note was written), the buttons are back.
  const versions = JSON.stringify([conflict.this_hash, conflict.other_hash]);
  const [busyFor, setBusyFor] = useState<string | null>(null);
  const busy = busyFor === versions;
  const { source } = conflict;
  const copy = source.kind === "copy" ? source.copy : null;
  const intro = source.kind === "copy" ? t("syncConflict.fromCopy", { tool: SYNC_TOOL_NAMES[source.tool] }) : t("syncConflict.fromMarkers");
  const thisLabel = source.kind === "copy" ? t("syncConflict.thisNote") : source.ours === "" ? t("syncConflict.thisSide") : t("syncConflict.thisSideNamed", { label: source.ours });
  const otherLabel =
    source.kind === "copy" ? t("syncConflict.theCopy", { tool: SYNC_TOOL_NAMES[source.tool] }) : source.theirs === "" ? t("syncConflict.otherSide") : t("syncConflict.otherSideNamed", { label: source.theirs });
  const done = { merge: "syncConflict.merged", keep_this: "syncConflict.keptThis", keep_other: "syncConflict.keptOther" } as const;

  const resolve = async (choice: SyncConflictChoice) => {
    setBusyFor(versions);
    try {
      // Text typed in the note's editor and not yet saved is saved first: the choice is refused
      // then (the note changed since the card showed it) rather than written over it (E13).
      const unsaved = await saveOpenEditor(conflict.vault, conflict.path);
      if (unsaved !== null) throw unsaved;
      const result = await core.resolveSyncConflict(conflict.vault, { path: conflict.path, copy, choice, this_hash: conflict.this_hash, other_hash: conflict.other_hash });
      // The buttons stay off for these versions: the card goes once the core lists the conflict no
      // more, and a second choice before then would be refused (its versions are gone).
      bump();
      onWritten?.();
      undoToast(conflict.vault, result, t(done[choice], { note: conflict.note_title }), t("changes.undone"), onWritten);
    } catch (raw) {
      setBusyFor(null);
      report(raw);
      // A version changed since: the card shows the new ones (R-3.6.142).
      if (toCoreError(raw).code === "conflict") bump();
    }
  };

  return (
    <article className="conflict" aria-label={t("syncConflict.label", { note: conflict.note_title })}>
      {showNote && <ConflictNoteLink conflict={conflict} />}
      <p className="conflict__intro">{intro}</p>
      <div className="conflict__sides">
        <div className="conflict__side">
          <p className="conflict__who">{thisLabel}</p>
          <pre className="conflict__text">{conflict.this_text}</pre>
        </div>
        <div className="conflict__side">
          <p className="conflict__who">{otherLabel}</p>
          <pre className="conflict__text">{conflict.other_text}</pre>
        </div>
      </div>
      <details className="conflict__differences" open>
        <summary>{t("syncConflict.differences")}</summary>
        <Comparison
          lines={conflict.differences}
          labels={{
            same: t("syncConflict.same"),
            removed: thisLabel,
            added: otherLabel,
            removedLine: (line) => t("syncConflict.lineOnly", { side: thisLabel, line }),
            addedLine: (line) => t("syncConflict.lineOnly", { side: otherLabel, line }),
          }}
        />
      </details>
      <p className="conflict__hint">{t("syncConflict.mergeHint", { count: conflict.merge_conflicts })}</p>
      <div className="dialog__actions">
        <button type="button" className="button" disabled={busy} onClick={() => void resolve("keep_this")}>
          {t("syncConflict.keepThis")}
        </button>
        <button type="button" className="button" disabled={busy} onClick={() => void resolve("keep_other")}>
          {t(source.kind === "copy" ? "syncConflict.keepCopy" : "syncConflict.keepOther")}
        </button>
        <button type="button" className="button button--primary" disabled={busy} onClick={() => void resolve("merge")}>
          {t("syncConflict.merge")}
        </button>
      </div>
    </article>
  );
}
