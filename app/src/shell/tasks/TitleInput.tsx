// SPDX-License-Identifier: AGPL-3.0-or-later
// A task title being edited (R-3.6.13, R-3.6.98; friendlier-linking §3.7, §Q13): `[[` suggests
// notes and headings, `[[@` tasks, as in the Outcome field, and Mod+K opens the "Link to…" picker
// at the selection, the link written in the task's note (its folder for "Create note").
import { useEffect, useRef, useState } from "react";
import type { TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { matchesChord, type Chord } from "../../shortcuts/keymap";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import type { CardAnchor } from "../editor/linkCard";
import { LinkPicker } from "../links/LinkPicker";
import { useLinkSuggest } from "../links/useLinkSuggest";

/** Mod+K: the link key in a note's text (R-3.6.50) and in a title being edited (R-3.6.98). */
const LINK_KEY: Chord = { key: "k", mod: true };

/** The picker's place in the title: the selection it replaces and its text. */
interface TitlePick {
  readonly from: number;
  readonly to: number;
  readonly text: string;
  readonly anchor: CardAnchor;
}

export function TitleInput({
  row,
  onEnter,
  onEscape,
  onBlur,
  onText,
  invalid,
  className = "task__edit",
}: {
  readonly row: TaskRow;
  /** The id of the message saying the title is missing (R-3.6.167): marks the field invalid. */
  readonly invalid?: string | undefined;
  readonly onEnter: (title: string) => void;
  readonly onEscape: () => void;
  /** Focus left the field (not for the picker it opened), for `next` (null: nothing in the page). */
  readonly onBlur?: ((title: string, next: Element | null) => void) | undefined;
  /** Each change of the text. */
  readonly onText?: ((title: string) => void) | undefined;
  /** The field's class: the opened task's title, or the edit box's (as the box adding a task). */
  readonly className?: string;
}) {
  const t = useT();
  const keyboard = useKeyboardPlatform();
  const suggest = useLinkSuggest({ vault: row.vault, initial: row.title, tasks: true, label: t("link.suggestions") });
  const [pick, setPick] = useState<TitlePick | null>(null);
  /** The picker has focus: the field's blur is not the end of the edit. */
  const picking = useRef(false);
  const input = suggest.field.ref;
  const text = suggest.text;
  useEffect(() => {
    onText?.(text);
  }, [text, onText]);
  // Focus moves into the field the user just asked to edit.
  useEffect(() => {
    input.current?.focus();
  }, [input]);

  /** Back in the field, the caret at `caret` (or where it was). */
  const back = (caret: number | null = null) => {
    picking.current = false;
    suggest.focusAt(caret);
    setPick(null);
  };

  return (
    <span className="title-input">
      <input
        {...suggest.field}
        className={className}
        aria-label={t("task.editTitle")}
        aria-invalid={invalid === undefined ? undefined : true}
        aria-describedby={invalid}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (suggest.onKeyDown(event)) return;
          if (matchesChord(event, LINK_KEY, keyboard)) {
            // Mod+K in a title is the link key, as in a note's text (R-3.6.98), not the one field.
            event.preventDefault();
            const field = event.currentTarget;
            const from = field.selectionStart ?? field.value.length;
            const to = field.selectionEnd ?? from;
            const box = field.getBoundingClientRect();
            picking.current = true;
            setPick({ from, to, text: field.value.slice(from, to), anchor: { left: box.left, top: box.top, bottom: box.bottom } });
            return;
          }
          if (event.key === "Enter") onEnter(event.currentTarget.value);
          if (event.key === "Escape") onEscape();
        }}
        onBlur={(event) => {
          if (!picking.current) onBlur?.(event.currentTarget.value, event.relatedTarget);
        }}
      />
      {suggest.listbox}
      {pick !== null && (
        <LinkPicker
          vault={row.vault}
          from={row.path}
          anchor={pick.anchor}
          text={pick.text}
          inTableCell={false}
          onLink={false}
          onInsert={(link) => {
            const value = suggest.text;
            const next = `${value.slice(0, pick.from)}${link}${value.slice(pick.to)}`;
            const caret = pick.from + link.length;
            back(caret);
            suggest.edit(next, caret);
          }}
          onRemove={() => {
            back();
          }}
          onClose={() => {
            back();
          }}
        />
      )}
    </span>
  );
}
