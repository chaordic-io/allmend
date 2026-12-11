// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's title edited in place with its description below it (R-3.6.14, R-3.6.167): Enter in
// the title or Ctrl/Cmd+Enter in the description saves both, Escape cancels; focus moving between
// the two keeps the edit, focus leaving both cancels it, as leaving the title did before.
import { useCallback, useRef } from "react";
import { useCore } from "../../core/CoreProvider";
import { CoreErrorMessage } from "../CoreErrorMessage";
import type { TaskRow } from "../../core/types";
import { useLoad } from "../useLoad";
import { DescriptionBox } from "./DescriptionBox";
import { descriptionLines } from "./description";
import { TitleInput } from "./TitleInput";

/** The ref a row's task is read by. */
const refOf = (row: TaskRow) => ({ vault: row.vault, path: row.path, line: row.line, id: row.id });

export function InlineTaskEdit({
  row,
  onSave,
  onCancel,
}: {
  readonly row: TaskRow;
  /**
   * Saves the title and, when it changed, the description's lines (`null`: unchanged, or not
   * loaded yet, so nothing is written for it).
   */
  readonly onSave: (title: string, description: readonly string[] | null) => void;
  readonly onCancel: () => void;
}) {
  const core = useCore();
  const group = useRef<HTMLDivElement>(null);
  // The prose as the panel has it (R-3.1.61), read once, when the edit opens: the box holds what
  // it opened with, so what is typed is compared with that, and a later read (the task's line
  // moved) neither writes back the prose it replaced nor empties the box.
  const detail = useLoad(() => core.getTask(refOf(row)), [core]);
  const loaded = detail.status === "ready" ? detail.value.description : null;
  const text = useRef("");
  const title = useRef(row.title);
  const done = useRef(false);
  const onText = useCallback((next: string) => {
    text.current = next;
  }, []);

  const changed = (): readonly string[] | null => {
    if (loaded === null) return null;
    const lines = descriptionLines(text.current);
    return lines.join("\n") === loaded.join("\n") ? null : lines;
  };
  const save = (titleText: string) => {
    if (done.current) return;
    done.current = true;
    onSave(titleText, changed());
  };
  const cancel = () => {
    if (done.current) return;
    done.current = true;
    onCancel();
  };
  /** Focus went to `next`: still inside the edit, or gone. */
  const left = (next: Element | null) => {
    if (next !== null && group.current?.contains(next) === true) return;
    cancel();
  };

  return (
    <div className="task__edit-group" ref={group}>
      <TitleInput
        row={row}
        onEnter={save}
        onEscape={cancel}
        onBlur={(value, next) => {
          title.current = value;
          left(next);
        }}
      />
      {/* Remounted once the prose is read, so it opens with it. */}
      <DescriptionBox
        key={detail.status}
        vault={row.vault}
        initial={loaded === null ? "" : loaded.join("\n")}
        // Until the prose is read nothing is typed, so nothing typed is lost. A failed read
        // leaves the box read-only but focusable, so Tab from the title keeps the title's edit.
        disabled={detail.status === "loading"}
        readOnly={detail.status === "error"}
        onText={onText}
        onSave={() => {
          const input = group.current?.querySelector<HTMLInputElement>("input.task__edit");
          save(input?.value ?? title.current);
        }}
        onEscape={cancel}
        onBlur={(event) => {
          left(event.relatedTarget);
        }}
      />
      {detail.status === "error" && <CoreErrorMessage error={detail.error} />}
    </div>
  );
}
