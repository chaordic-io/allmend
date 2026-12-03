// SPDX-License-Identifier: AGPL-3.0-or-later
// The notes tree's filter (R-3.6.41; docs/decisions/2026-11-29-one-search-field-for-search-quick-open-and-commands-the-note.md):
// no field of its own. Typing while the tree has focus starts it, shown as a "Filtering: …" chip
// whose field then takes the typing; Escape or the chip's clear button ends it. A filter icon in
// the tree's header starts it for pointer users. What it matches is the tree's own logic
// (./tree.ts `treeRows`), and in the sidebar the same text narrows "Recent".
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useT } from "../../i18n/useT";

export interface TreeFilter {
  /** The text the tree is narrowed by ("" shows everything). */
  readonly text: string;
  /** Whether the chip is shown. */
  readonly on: boolean;
  /** Starts the filter, or adds `typed` to it, and puts the caret at the end of the chip's field. */
  readonly start: (typed: string) => void;
  readonly set: (text: string) => void;
  /** Clears the filter and hides the chip. */
  readonly end: () => void;
  /** Changes whenever the chip's field is to take focus. */
  readonly focusToken: number;
}

export function useTreeFilter(): TreeFilter {
  const [state, setState] = useState({ text: "", on: false, focusToken: 0 });
  const start = useCallback((typed: string) => {
    setState((s) => ({ text: s.on ? s.text + typed : typed, on: true, focusToken: s.focusToken + 1 }));
  }, []);
  const set = useCallback((text: string) => {
    setState((s) => ({ ...s, text }));
  }, []);
  const end = useCallback(() => {
    setState((s) => ({ ...s, text: "", on: false }));
  }, []);
  return useMemo(() => ({ ...state, start, set, end }), [state, start, set, end]);
}

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** Whether `key` is one character as the user sees it (`é`, `日`, an emoji), not a key's name. */
function isOneCharacter(key: string): boolean {
  const all = graphemes.segment(key)[Symbol.iterator]();
  return !all.next().done && all.next().done === true;
}

/**
 * Whether a key pressed on a tree row types into its filter: one printable character with no
 * Ctrl, Cmd or Alt held (Shift is a capital), never a key the tree uses itself (arrows, Home, End,
 * Enter, F2, Delete, the menu key are named by several characters). A space starts nothing, but
 * goes into a filter already started (a second word). `q`, quick capture's key outside fields
 * (R-3.6.3), types into the filter here, as in any field (assumed 2026-11-29, not confirmed).
 */
export function typesIntoFilter(event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">, filtering: boolean): boolean {
  if (event.ctrlKey || event.metaKey || event.altKey) return false;
  if (!isOneCharacter(event.key)) return false;
  return event.key !== " " || filtering;
}

/**
 * Focuses a row of the tree inside `container`: its current row (the one that takes Tab), or with
 * `first` its first row (R-3.6.41: Down or Enter in the chip's field).
 */
export function focusTreeIn(container: Element | null, first = false): void {
  container?.querySelector<HTMLElement>(first ? '[role="treeitem"]' : '[role="treeitem"][tabindex="0"]')?.focus();
}

/** "Filtering: …" with the filter's text in a field and a clear button. */
export function FilterChip({ filter, onLeave }: { readonly filter: TreeFilter; readonly onLeave: (first: boolean) => void }) {
  const t = useT();
  const field = useRef<HTMLInputElement>(null);
  const { focusToken, on } = filter;
  useEffect(() => {
    const input = field.current;
    if (input === null) return;
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  }, [focusToken]);
  // Ended from the chip: back to the tree once it shows every row again (the row it was on).
  const leaving = useRef(false);
  useEffect(() => {
    if (on || !leaving.current) return;
    leaving.current = false;
    onLeave(false);
  }, [on, onLeave]);
  if (!on) return null;
  const finish = () => {
    leaving.current = true;
    filter.end();
  };
  return (
    <div className="filter-chip">
      <span className="filter-chip__label" aria-hidden="true">
        {t("notes.filtering")}
      </span>
      <input
        ref={field}
        type="search"
        className="filter-chip__field"
        aria-label={t("notes.filter")}
        value={filter.text}
        onChange={(event) => {
          filter.set(event.target.value);
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            finish();
          } else if (event.key === "ArrowDown" || event.key === "Enter") {
            // Into the narrowed tree, at its first row.
            event.preventDefault();
            onLeave(true);
          }
        }}
        onBlur={() => {
          // An emptied filter left behind is no filter: the chip goes.
          if (filter.text === "") filter.end();
        }}
      />
      <button
        type="button"
        className="filter-chip__clear"
        aria-label={t("notes.clearFilter")}
        title={t("notes.clearFilter")}
        // Keeps the field's blur from ending the filter first, so focus goes where finish says.
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={finish}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M7 7l10 10M17 7L7 17" />
        </svg>
      </button>
    </div>
  );
}

/** The filter icon in a tree's header: starts the filter for pointer users (or focuses it). */
export function FilterButton({ filter }: { readonly filter: TreeFilter }) {
  const t = useT();
  return (
    <button
      type="button"
      className="add-button"
      aria-label={t("notes.filter")}
      title={t("notes.filter")}
      onClick={() => {
        filter.start("");
      }}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M4 5h16l-6 7.5V19l-4-2v-4.5z" />
      </svg>
    </button>
  );
}
