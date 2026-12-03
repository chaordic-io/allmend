// SPDX-License-Identifier: AGPL-3.0-or-later
import { useT } from "../../i18n/useT";
import { ConflictCard } from "../ConflictCard";
import { SyncConflictCard, syncConflictKey } from "../SyncConflictCard";
import { EmptyState } from "../EmptyState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { useConflicts } from "../SharedConflicts";

/** Every open conflict, reached from the global indicator (06 "Conflicts"): what sync tools and git left first (R-3.6.142), then the conflict callouts. */
export function ConflictsView() {
  const t = useT();
  // The lists the sidebar's count reads (SharedConflicts).
  const conflicts = useConflicts();
  const error = conflicts.synced.status === "error" ? conflicts.synced.error : conflicts.callouts.status === "error" ? conflicts.callouts.error : null;
  if (error !== null) return <CoreErrorMessage error={error} />;
  if (conflicts.synced.status !== "ready" || conflicts.callouts.status !== "ready") return <p className="section__status">{t("list.loading")}</p>;
  const synced = conflicts.synced.value;
  const callouts = conflicts.callouts.value;
  if (synced.length === 0 && callouts.length === 0) return <EmptyState title={t("conflict.noneTitle")} body={t("conflict.noneBody")} />;
  return (
    <div className="conflicts">
      {synced.map((conflict) => (
        <SyncConflictCard key={syncConflictKey(conflict)} conflict={conflict} showNote />
      ))}
      {callouts.map((conflict) => (
        <ConflictCard key={conflict.id} conflict={conflict} showNote />
      ))}
    </div>
  );
}
