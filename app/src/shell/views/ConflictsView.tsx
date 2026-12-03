// SPDX-License-Identifier: AGPL-3.0-or-later
import { useCore } from "../../core/CoreProvider";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { ConflictCard } from "../ConflictCard";
import { EmptyState } from "../EmptyState";
import { CoreErrorMessage } from "../CoreErrorMessage";

import { useLoad } from "../useLoad";

/** Every open conflict, reached from the global indicator (06 "Conflicts"). */
export function ConflictsView() {
  const t = useT();
  const core = useCore();
  const { scope, revision } = useAppState();
  const conflicts = useLoad(() => core.listConflicts(scope), [core, scope, revision]);
  if (conflicts.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (conflicts.status === "error")
    return (
      <CoreErrorMessage error={conflicts.error} />
    );
  if (conflicts.value.length === 0) return <EmptyState title={t("conflict.noneTitle")} body={t("conflict.noneBody")} />;
  return (
    <div className="conflicts">
      {conflicts.value.map((conflict) => (
        <ConflictCard key={conflict.id} conflict={conflict} showNote />
      ))}
    </div>
  );
}
