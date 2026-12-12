// SPDX-License-Identifier: AGPL-3.0-or-later
// The "Description" box (R-3.6.167): under the title of a task being added, once asked for, and in
// the opened task while its description is edited. Enter starts a line, Ctrl/Cmd+Enter saves,
// Escape cancels, `[[` suggests notes as the comments box does. The list's keys never act from it.
import { useEffect, useId } from "react";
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
  autoFocus = false,
  onText,
  onSave,
  onEscape,
}: {
  readonly vault: VaultId;
  /** The text it opens with (the opened task's description when it is edited). */
  readonly initial: string;
  /** Takes focus when it appears: it was just asked for ("Description", "Edit"). */
  readonly autoFocus?: boolean;
  /** Each change of the text. */
  readonly onText: (text: string) => void;
  /** Ctrl/Cmd+Enter. */
  readonly onSave: () => void;
  readonly onEscape: () => void;
}) {
  const t = useT();
  const keyboard = useKeyboardPlatform();
  const hintId = useId();
  const suggest = useLinkSuggest<HTMLTextAreaElement>({ vault, initial, tasks: false, label: t("taskNotes.suggestions") });
  const text = suggest.text;
  const field = suggest.field.ref;
  useEffect(() => {
    if (autoFocus) field.current?.focus();
  }, [autoFocus, field]);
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
      />
      {suggest.listbox}
      <span id={hintId} className="visually-hidden">
        {t("task.descriptionHint", { mod: keyboard === "mac" ? "⌘" : t("shortcut.mod") })}
      </span>
    </>
  );
}
