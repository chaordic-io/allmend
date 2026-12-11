// SPDX-License-Identifier: AGPL-3.0-or-later
// The small "Description" box under a task's title where tasks are added and edited in place
// (R-3.6.167): Enter starts a line, Ctrl/Cmd+Enter saves as Enter in the title does, Escape
// cancels, `[[` suggests notes as the comments box does. The list's keys never act from it.
import { useEffect, useId, type FocusEvent } from "react";
import type { VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { useLinkSuggest } from "../links/useLinkSuggest";

/** The box's height in lines: two, growing with the text to six. */
export function descriptionRows(text: string): number {
  return Math.min(6, Math.max(2, text.split("\n").length));
}

export function DescriptionBox({
  vault,
  initial,
  disabled = false,
  readOnly = false,
  onText,
  onSave,
  onEscape,
  onBlur,
}: {
  readonly vault: VaultId;
  /** The text it opens with (a task's prose when it is edited in place). */
  readonly initial: string;
  /** While the task's prose is loading: nothing can be typed yet. */
  readonly disabled?: boolean;
  /** The task's prose could not be read: the box takes focus, but nothing can be typed. */
  readonly readOnly?: boolean;
  /** Each change of the text. */
  readonly onText: (text: string) => void;
  /** Ctrl/Cmd+Enter. */
  readonly onSave: () => void;
  readonly onEscape: () => void;
  readonly onBlur?: (event: FocusEvent<HTMLTextAreaElement>) => void;
}) {
  const t = useT();
  const keyboard = useKeyboardPlatform();
  const hintId = useId();
  const suggest = useLinkSuggest<HTMLTextAreaElement>({ vault, initial, tasks: false, label: t("taskNotes.suggestions") });
  const text = suggest.text;
  useEffect(() => {
    onText(text);
  }, [text, onText]);
  return (
    <>
      <textarea
        {...suggest.field}
        className="task-description__input"
        aria-label={t("detail.description")}
        aria-describedby={hintId}
        placeholder={t("detail.description")}
        rows={descriptionRows(text)}
        disabled={disabled}
        readOnly={readOnly}
        onKeyDown={(event) => {
          // Nothing outside acts on what is typed here (the list's keys, R-3.6.14).
          event.stopPropagation();
          if (suggest.onKeyDown(event)) return;
          if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
            event.preventDefault();
            onSave();
          } else if (event.key === "Escape") {
            event.preventDefault();
            onEscape();
          }
        }}
        onBlur={onBlur}
      />
      {suggest.listbox}
      <span id={hintId} className="visually-hidden">
        {t("task.descriptionHint", { mod: keyboard === "mac" ? "⌘" : t("shortcut.mod") })}
      </span>
    </>
  );
}
