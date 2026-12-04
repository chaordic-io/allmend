// SPDX-License-Identifier: AGPL-3.0-or-later
// The note's outline (R-3.6.101): a `nav` named "Outline" holding the headings as nested lists,
// the one the view's top is in marked `aria-current="location"`. One tab stop (a roving tab
// index, as the notes tree has): the arrows, Home and End move between the headings, Enter or a
// click jumps to one. It shows in the note's side panel and, below 1,100 px, in the note bar's
// "Outline" popover (./NoteEditor.tsx).
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import type { Heading } from "../../core/types";
import { useT } from "../../i18n/useT";
import { outlineTree, type OutlineItem } from "./outlineTree";

export function Outline({
  headings,
  current,
  onJump,
  autoFocus = false,
  onEscape,
}: {
  readonly headings: readonly Heading[];
  /** The index of the heading the view's top is in, or null. */
  readonly current: number | null;
  /** Jumps to the heading at `index` in `headings`. */
  readonly onJump: (index: number) => void;
  /** Focus the current heading (or the first) when it mounts: the popover's list. */
  readonly autoFocus?: boolean;
  /** Escape in the list: the popover closes. */
  readonly onEscape?: () => void;
}) {
  const t = useT();
  const titleId = useId();
  const list = useRef<HTMLDivElement>(null);
  // The heading that holds the tab stop: the one last moved to, else the current one.
  const [focused, setFocused] = useState<number | null>(null);
  const stop = focused !== null && focused < headings.length ? focused : (current ?? 0);
  const buttons = () => [...(list.current?.querySelectorAll<HTMLButtonElement>("button[data-index]") ?? [])];
  // Into the list as the popover opens: on the heading holding the tab stop.
  useEffect(() => {
    if (autoFocus) list.current?.querySelector<HTMLButtonElement>('button[tabindex="0"]')?.focus();
  }, [autoFocus]);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape" && onEscape !== undefined) {
      event.preventDefault();
      event.stopPropagation();
      onEscape();
      return;
    }
    const all = buttons();
    // `:focus`, not `document.activeElement`, as the menus do.
    const at = all.findIndex((b) => b.matches(":focus"));
    const next =
      event.key === "ArrowDown" ? Math.min(at + 1, all.length - 1) : event.key === "ArrowUp" ? Math.max(at - 1, 0) : event.key === "Home" ? 0 : event.key === "End" ? all.length - 1 : null;
    if (next === null || at === -1) return;
    event.preventDefault();
    const target = all[next];
    if (target === undefined) return;
    setFocused(Number(target.dataset["index"]));
    target.focus();
  };
  const item = (heading: OutlineItem) => (
    <li key={heading.index}>
      <button
        type="button"
        className={`outline__item outline__item--${String(Math.min(Math.max(heading.level, 1), 6))}`}
        data-index={heading.index}
        tabIndex={heading.index === stop ? 0 : -1}
        aria-current={heading.index === current ? "location" : undefined}
        onFocus={() => {
          setFocused(heading.index);
        }}
        onClick={() => {
          onJump(heading.index);
        }}
      >
        {heading.text}
      </button>
      {heading.children.length > 0 && <ul className="outline__list">{heading.children.map(item)}</ul>}
    </li>
  );
  return (
    <nav className="outline" aria-labelledby={titleId}>
      <h2 id={titleId} className="note__side-title">
        {t("outline.title")}
      </h2>
      {headings.length === 0 ? (
        <p className="detail__empty">{t("outline.empty")}</p>
      ) : (
        <div ref={list} onKeyDown={onKeyDown}>
          <ul className="outline__list">{outlineTree(headings).map(item)}</ul>
        </div>
      )}
    </nav>
  );
}
