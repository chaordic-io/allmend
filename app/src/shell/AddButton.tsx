// SPDX-License-Identifier: AGPL-3.0-or-later
// The "+" beside a sidebar heading (Projects, Notes) and above a project's notes tree: one control
// for every "make a new one" action, so an action never looks like an item of the list below it
// (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
import type { MouseEvent } from "react";

export function AddButton({
  label,
  menu = false,
  onClick,
}: {
  /** The accessible name and the tooltip: "New project", "New note or folder". */
  readonly label: string;
  /** Whether it opens a menu (New note / New folder) rather than acting at once. */
  readonly menu?: boolean;
  readonly onClick: (event: MouseEvent<HTMLButtonElement>) => void;
}) {
  return (
    <button type="button" className="add-button" aria-label={label} title={label} aria-haspopup={menu ? "menu" : undefined} onClick={onClick}>
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M12 5v14M5 12h14" />
      </svg>
    </button>
  );
}
