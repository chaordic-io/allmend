// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.70: a held task's chip on its row, beside the status chip and never in its place.
import type { TaskRow } from "../../core/types";
import { useList, useT } from "../../i18n/useT";
import { holderNames, holdShown } from "./claims";

/**
 * "Taken by claude" for a task someone holds; "Stale" once the claim has gone unchanged for the
 * vault's set time, its tooltip (and what screen readers hear) saying who holds it. A hold that
 * names nobody shows no chip while fresh (the status chip says enough), the stale chip once stale.
 */
export function HoldChip({ row }: { readonly row: TaskRow }) {
  const t = useT();
  const list = useList();
  const hold = row.hold;
  if (!holdShown(hold)) return null;
  const said =
    hold.by.length === 0
      ? t("task.heldStaleSomeone")
      : t(hold.stale ? "task.heldStaleBy" : "task.heldBy", { names: holderNames(t, list, hold.by, true) });
  const shown = hold.stale ? t("task.heldStale") : t("task.heldBy", { names: holderNames(t, list, hold.by, false) });
  return (
    <span className={`chip chip--held${hold.stale ? " chip--stale" : ""}`} title={said}>
      {hold.stale && (
        <svg className="chip__icon" viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="8" cy="8" r="6" />
          <path d="M8 4.5V8l2.5 1.5" />
        </svg>
      )}
      <span className="chip__text" aria-hidden="true">
        {shown}
      </span>
      <span className="visually-hidden">{said}</span>
    </span>
  );
}
