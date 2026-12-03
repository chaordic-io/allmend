// SPDX-License-Identifier: AGPL-3.0-or-later
// The grouped listbox under a combobox (the one field, R-3.6.54; the "Link to…" picker,
// R-3.6.98): options in labelled groups, then an ungrouped last row. The combobox keeps focus and
// points at the selected option with `aria-activedescendant`; a click picks without taking focus.
import type { ReactNode } from "react";

/** An option and its place in the whole list (what the arrow keys and `aria-activedescendant` count). */
export interface Indexed<C> {
  readonly c: C;
  readonly i: number;
}

export interface ListGroup<C> {
  readonly key: string;
  readonly label: string;
  readonly items: readonly Indexed<C>[];
}

/** `choices` with their places, in groups of the kinds each group takes; empty groups left out. */
export function groupChoices<C>(choices: readonly C[], groups: readonly { readonly key: string; readonly label: string; readonly test: (c: C) => boolean }[]): ListGroup<C>[] {
  const indexed = choices.map((c, i) => ({ c, i }));
  return groups.map((g) => ({ key: g.key, label: g.label, items: indexed.filter(({ c }) => g.test(c)) })).filter((g) => g.items.length > 0);
}

/** One option: the combobox keeps focus, a press picks it. */
export function ListOption({
  id,
  selected,
  className,
  disabled = false,
  onPick,
  children,
}: {
  readonly id: string;
  readonly selected: boolean;
  readonly className: string;
  /** Listed but unavailable (`aria-disabled`); picking it is the caller's to refuse. */
  readonly disabled?: boolean;
  readonly onPick: () => void;
  readonly children: ReactNode;
}) {
  return (
    <div
      id={id}
      role="option"
      aria-selected={selected}
      aria-disabled={disabled ? true : undefined}
      className={className}
      onMouseDown={(event) => {
        event.preventDefault();
        onPick();
      }}
    >
      {children}
    </div>
  );
}

/** The listbox: what comes first (an error, "nothing found"), the groups, then the last row. */
export function GroupedList<C>({
  id,
  label,
  groups,
  option,
  before,
  last,
  className = "palette__list",
}: {
  readonly id: string;
  readonly label: string;
  readonly groups: readonly ListGroup<C>[];
  readonly option: (item: Indexed<C>) => ReactNode;
  readonly before?: ReactNode;
  readonly last?: ReactNode;
  readonly className?: string;
}) {
  return (
    <div id={id} role="listbox" aria-label={label} className={className}>
      {before}
      {groups.map((group) => (
        <div key={group.key} role="group" aria-label={group.label}>
          <p className="palette__group" aria-hidden="true">
            {group.label}
          </p>
          {group.items.map(option)}
        </div>
      ))}
      {last}
    </div>
  );
}
