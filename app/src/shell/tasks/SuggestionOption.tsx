// SPDX-License-Identifier: AGPL-3.0-or-later
// One note suggestion in a field's listbox (the Outcome field, R-3.6.71, and "Attach a note or
// task…", R-3.6.85): the field keeps focus, a click picks the note.
import type { SearchHit } from "../../core/types";

export function SuggestionOption({
  hit,
  id,
  selected,
  onPick,
}: {
  readonly hit: SearchHit;
  readonly id: string;
  readonly selected: boolean;
  readonly onPick: (hit: SearchHit) => void;
}) {
  return (
    <li
      id={id}
      role="option"
      aria-selected={selected}
      className="outcome__option"
      onMouseDown={(event) => {
        // The field keeps focus; the click picks the note.
        event.preventDefault();
        onPick(hit);
      }}
    >
      <span className="outcome__option-title">{hit.label}</span>
      <span className="outcome__option-path">{hit.path}</span>
    </li>
  );
}
